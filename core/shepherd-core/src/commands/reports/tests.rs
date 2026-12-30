use std::sync::Arc;

use chrono::TimeDelta;

use super::*;
use crate::model::{
    Actor, ActorKind, Clock, CommandId, EpicCreate, GoalCreate, ProjectCreate, ProjectSettings,
    Task, TaskCreate, TaskStatus, TestClock,
};
use crate::model::{DocumentKind, SelectPlanInput};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{seed_actor, store_options, test_clock};

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
    project: ProjectId,
    task: Task,
    plan_rev: Uuid,
    finding_rev: Uuid,
}

fn ctx(actor: &Actor, clock: &TestClock, revision: Option<i64>) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: revision,
    }
}

async fn fixture(
    planning_required: bool,
    plan_review: ReviewPolicy,
    work_review: ReviewPolicy,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = Actor {
        id: crate::model::ActorId::generate(clock.now()),
        kind: ActorKind::Human,
        label: "owner".to_string(),
        revoked: false,
        created_at: clock.now(),
    };
    let registered = owner.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &registered).await }))
        .await
        .unwrap();
    let project = store
        .create_project(
            ctx(&owner, &clock, None),
            ProjectCreate {
                name: "P".to_string(),
                settings: Some(ProjectSettings {
                    memory: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let goal = store
        .create_goal(
            ctx(&owner, &clock, None),
            project,
            GoalCreate {
                title: "G".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let epic = store
        .create_epic(
            ctx(&owner, &clock, None),
            project,
            goal,
            EpicCreate {
                title: "E".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let task = store
        .create_task(
            ctx(&owner, &clock, None),
            project,
            epic,
            TaskCreate {
                title: "T".to_string(),
                description: None,
                type_key: "code".to_string(),
                planning_required: Some(planning_required),
                plan_review: Some(plan_review),
                work_review: Some(work_review),
            },
        )
        .await
        .unwrap()
        .value;
    let plan_rev = create_task_doc(&store, &owner, project, task.id, DocumentKind::Plan).await;
    let finding_rev =
        create_task_doc(&store, &owner, project, task.id, DocumentKind::Finding).await;
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
        project,
        task,
        plan_rev,
        finding_rev,
    }
}

async fn create_task_doc(
    store: &Store,
    owner: &Actor,
    project: ProjectId,
    task: TaskId,
    kind: DocumentKind,
) -> Uuid {
    crate::storage::testing::create_task_document(store, owner, project, task, kind)
        .await
        .latest_revision_id
        .as_uuid()
}

async fn select_plan(f: &Fixture, revision: Uuid) {
    let (task_revision, _, _, _) = task_state(f).await;
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(task_revision)),
            f.project,
            f.task.id,
            SelectPlanInput {
                document_revision_id: revision,
            },
        )
        .await
        .unwrap();
}

async fn claim(f: &Fixture, phase: ClaimPhase) -> (Uuid, String) {
    let grant = f
        .store
        .claim_task(
            ctx(&f.owner, &f.clock, Some(f.task.revision.value())),
            f.project,
            f.task.id,
            crate::model::ClaimInput {
                phase,
                submission_id: None,
                ttl_seconds: None,
            },
            "claim-hash",
        )
        .await
        .unwrap()
        .into_inner();
    (grant.claim.id, grant.lease_token)
}

fn success_input(revisions: Vec<Uuid>) -> ReportInput {
    ReportInput {
        outcome: SessionOutcome::Succeeded,
        summary: "done".into(),
        failure_reason: String::new(),
        pull_request_url: None,
        client: None,
        client_session_id: None,
        learnings: None,
        document_revision_ids: revisions,
        links: serde_json::json!([]),
    }
}

fn failed_input() -> ReportInput {
    ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "attempt failed".into(),
        failure_reason: "boom".into(),
        pull_request_url: None,
        client: None,
        client_session_id: None,
        learnings: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    }
}

async fn report(
    f: &Fixture,
    actor: &Actor,
    claim_id: Uuid,
    token: &str,
    input: ReportInput,
) -> Result<Replay<Session>, DomainError> {
    f.store
        .report_claim(
            ctx(actor, &f.clock, None),
            f.project,
            claim_id,
            token,
            input,
            "report-hash",
        )
        .await
}

async fn task_state(f: &Fixture) -> (i64, String, String, i64) {
    let row: (i64, String, String, i64) =
        sqlx::query_as("SELECT revision, status, phase, attempt_count FROM tasks WHERE id = ?1")
            .bind(f.task.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    row
}

async fn claim_status(f: &Fixture, claim_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM claims WHERE id = ?1")
        .bind(claim_id.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap()
}

async fn session_revisions(f: &Fixture) -> Vec<String> {
    let text: String =
        sqlx::query_scalar("SELECT document_revision_ids FROM sessions WHERE task_id = ?1")
            .bind(f.task.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    serde_json::from_str(&text).unwrap()
}

async fn report_event_types(f: &Fixture) -> Vec<String> {
    sqlx::query_scalar("SELECT type FROM events WHERE action = 'reportClaim' ORDER BY id")
        .fetch_all(f.store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn execute_report_success_completes_task_and_cascades() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let session = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap()
    .into_inner();
    assert_eq!(session.outcome, SessionOutcome::Succeeded);
    assert_eq!(claim_status(&f, claim_id).await, "reported");
    let (revision, status, phase, attempts) = task_state(&f).await;
    assert_eq!(status, TaskStatus::Done.as_str());
    assert_eq!(phase, TaskPhase::Complete.as_str());
    assert_eq!(attempts, 1);
    assert!(revision > f.task.revision.value());
    let (kind, sub_status): (String, String) =
        sqlx::query_as("SELECT kind, status FROM submissions WHERE task_id = ?1")
            .bind(f.task.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!((kind.as_str(), sub_status.as_str()), ("work", "accepted"));
    let epic_status: String = sqlx::query_scalar(
        "SELECT status FROM epics WHERE id = (SELECT epic_id FROM tasks WHERE id = ?1)",
    )
    .bind(f.task.id.to_string())
    .fetch_one(f.store.pool())
    .await
    .unwrap();
    assert_eq!(epic_status, "done");
    let events = report_event_types(&f).await;
    assert!(events.contains(&"task.changed".to_string()));
    assert!(events.contains(&"claim.changed".to_string()));
    assert!(events.contains(&"submission.changed".to_string()));
    assert!(events.contains(&"session.recorded".to_string()));
    assert!(events.contains(&"epic.changed".to_string()));
}

#[tokio::test]
async fn execute_report_success_with_review_pends_work_submission() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::Human).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap();
    let (_, status, phase, attempts) = task_state(&f).await;
    assert_eq!(phase, TaskPhase::WorkReview.as_str());
    assert_eq!(status, TaskStatus::Active.as_str());
    assert_eq!(attempts, 1);
    let (kind, sub_status, policy): (String, String, String) =
        sqlx::query_as("SELECT kind, status, policy FROM submissions WHERE task_id = ?1")
            .bind(f.task.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(
        (kind.as_str(), sub_status.as_str(), policy.as_str()),
        ("work", "pending", "human")
    );
}

#[tokio::test]
async fn execute_report_failed_counts_attempt_and_keeps_phase() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    report(&f, &f.owner, claim_id, &token, failed_input())
        .await
        .unwrap();
    let (revision, status, phase, attempts) = task_state(&f).await;
    assert_eq!(phase, TaskPhase::Execution.as_str());
    assert_eq!(status, TaskStatus::Active.as_str());
    assert_eq!(attempts, 1);
    assert!(revision > f.task.revision.value());
    assert_eq!(claim_status(&f, claim_id).await, "reported");
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(sessions, 1);
}

#[tokio::test]
async fn report_stores_and_returns_the_client_session() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let mut input = failed_input();
    input.client = Some("vibe".into());
    input.client_session_id = Some("01994a00-0000-7000-8000-000000000001".into());
    let session = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap()
        .into_inner();
    assert_eq!(session.client, "vibe");
    assert_eq!(
        session.client_session_id,
        "01994a00-0000-7000-8000-000000000001"
    );
    let stored: (String, String) =
        sqlx::query_as("SELECT client, client_session_id FROM sessions WHERE id = ?1")
            .bind(session.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(
        stored,
        (
            "vibe".to_string(),
            "01994a00-0000-7000-8000-000000000001".to_string()
        )
    );
}

#[tokio::test]
async fn report_without_client_fields_stores_empty_strings() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let session = report(&f, &f.owner, claim_id, &token, failed_input())
        .await
        .unwrap()
        .into_inner();
    assert_eq!(session.client, "");
    assert_eq!(session.client_session_id, "");
    let stored: (String, String) =
        sqlx::query_as("SELECT client, client_session_id FROM sessions WHERE id = ?1")
            .bind(session.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(stored, (String::new(), String::new()));
}

#[tokio::test]
async fn plan_report_failed_bumps_revision_without_attempt() {
    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    report(&f, &f.owner, claim_id, &token, failed_input())
        .await
        .unwrap();
    let (revision, status, phase, attempts) = task_state(&f).await;
    assert_eq!(phase, TaskPhase::Planning.as_str());
    assert_eq!(status, TaskStatus::Active.as_str());
    assert_eq!(attempts, 0);
    assert!(revision > 2);
    let submissions: i64 = sqlx::query_scalar("SELECT count(*) FROM submissions")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(submissions, 0);
}

#[tokio::test]
async fn plan_report_success_without_review_accepts_submission() {
    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    select_plan(&f, f.plan_rev).await;
    report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.plan_rev]),
    )
    .await
    .unwrap();
    let (_, status, phase, attempts) = task_state(&f).await;
    assert_eq!(phase, TaskPhase::Execution.as_str());
    assert_eq!(status, TaskStatus::Active.as_str());
    assert_eq!(attempts, 0);
    let (selected, accepted): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT selected_plan_revision_id, accepted_plan_submission_id \
             FROM tasks WHERE id = ?1",
    )
    .bind(f.task.id.to_string())
    .fetch_one(f.store.pool())
    .await
    .unwrap();
    assert_eq!(selected.as_deref(), Some(f.plan_rev.to_string().as_str()));
    assert!(accepted.is_some());
    let (kind, sub_status): (String, String) =
        sqlx::query_as("SELECT kind, status FROM submissions WHERE task_id = ?1")
            .bind(f.task.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!((kind.as_str(), sub_status.as_str()), ("plan", "accepted"));
}

#[tokio::test]
async fn plan_report_success_with_review_pends_submission() {
    let f = fixture(true, ReviewPolicy::Human, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    select_plan(&f, f.plan_rev).await;
    report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.plan_rev]),
    )
    .await
    .unwrap();
    let (_, status, phase, _) = task_state(&f).await;
    assert_eq!(phase, TaskPhase::PlanReview.as_str());
    assert_eq!(status, TaskStatus::Active.as_str());
    let (kind, sub_status, policy): (String, String, String) =
        sqlx::query_as("SELECT kind, status, policy FROM submissions WHERE task_id = ?1")
            .bind(f.task.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(
        (kind.as_str(), sub_status.as_str(), policy.as_str()),
        ("plan", "pending", "human")
    );
}

#[tokio::test]
async fn plan_report_success_requires_prior_selection() {
    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    let err = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.plan_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
    assert_eq!(claim_status(&f, claim_id).await, "active");
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn duplicate_revision_ids_are_deduplicated() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.finding_rev, f.finding_rev, f.finding_rev]),
    )
    .await
    .unwrap();
    assert_eq!(session_revisions(&f).await, vec![f.finding_rev.to_string()]);
}

#[tokio::test]
async fn foreign_revision_ids_are_rejected_for_both_outcomes() {
    for (outcome, failure_reason) in [
        (SessionOutcome::Succeeded, String::new()),
        (SessionOutcome::Failed, "boom".to_string()),
    ] {
        let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
        let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
        let other = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
        let input = ReportInput {
            outcome,
            summary: "s".into(),
            failure_reason,
            pull_request_url: None,
            client: None,
            client_session_id: None,
            learnings: None,
            document_revision_ids: vec![other.finding_rev],
            links: serde_json::json!([]),
        };
        let err = report(&f, &f.owner, claim_id, &token, input)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                DomainError::Validation {
                    field: "document_revision_ids",
                    ..
                }
            ),
            "outcome {outcome:?} must reject foreign revisions"
        );
        assert_eq!(claim_status(&f, claim_id).await, "active");
    }
}

#[tokio::test]
async fn expired_claim_report_is_lease_invalid_and_reconciles() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    f.clock.advance(TimeDelta::seconds(1_000));
    let err = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, DomainError::LeaseInvalid));
    // The rejection rolls the reconciliation back with the transaction.
    assert_eq!(claim_status(&f, claim_id).await, "active");
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn wrong_actor_and_wrong_token_reports_are_lease_invalid() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let other = seed_actor(&f.store, ActorKind::Agent, "other").await;
    let err = report(
        &f,
        &other,
        claim_id,
        &token,
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, DomainError::LeaseInvalid));
    let err = report(
        &f,
        &f.owner,
        claim_id,
        "wrong-token",
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, DomainError::LeaseInvalid));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn phase_mismatch_is_invalid_state() {
    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    // A claim whose phase cannot match the task phase; the lease hash must
    // verify so the mismatch guard is what rejects the report.
    let claim_id = crate::model::new_v7(f.clock.now());
    let hash = crate::lease::lease_hash("seed-token");
    sqlx::query(
        "INSERT INTO claims (id, task_id, actor_id, phase, acquired_at, expires_at, \
             status, task_revision, lease_hash, project_id) VALUES (?1, ?2, ?3, 'execute', ?4, ?5, \
             'active', ?6, ?7, \
             (SELECT project_id FROM tasks WHERE id = ?2))",
    )
    .bind(claim_id.to_string())
    .bind(f.task.id.to_string())
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(format_ts(&(f.clock.now() + TimeDelta::seconds(300))))
    .bind(1)
    .bind(&hash)
    .execute(f.store.pool())
    .await
    .unwrap();
    let err = report(
        &f,
        &f.owner,
        claim_id,
        "seed-token",
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn execute_report_success_requires_a_revision() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let err = report(&f, &f.owner, claim_id, &token, success_input(Vec::new()))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "document_revision_ids",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn execute_report_success_requires_an_output_kind_revision() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    // The cited revision is task-owned but plan-kind: not an output.
    let err = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.plan_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "document_revision_ids",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn plan_report_selection_must_be_among_reported_revisions() {
    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    select_plan(&f, f.plan_rev).await;
    let err = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "document_revision_ids",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn review_claims_never_report() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let claim_id = crate::model::new_v7(f.clock.now());
    let hash = crate::lease::lease_hash("seed-token");
    sqlx::query(
        "INSERT INTO claims (id, task_id, actor_id, phase, acquired_at, expires_at, \
             status, task_revision, lease_hash, project_id) VALUES (?1, ?2, ?3, 'review', ?4, ?5, \
             'active', ?6, ?7, \
             (SELECT project_id FROM tasks WHERE id = ?2))",
    )
    .bind(claim_id.to_string())
    .bind(f.task.id.to_string())
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(format_ts(&(f.clock.now() + TimeDelta::seconds(300))))
    .bind(1)
    .bind(&hash)
    .execute(f.store.pool())
    .await
    .unwrap();
    let err = report(&f, &f.owner, claim_id, "seed-token", failed_input())
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
}

async fn flag_type(f: &Fixture) {
    sqlx::query(
        "UPDATE task_types SET requires_pull_request = 1 \
         WHERE project_id = ?1 AND key = 'code'",
    )
    .bind(f.project.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();
}

fn success_input_with_url(revisions: Vec<Uuid>, url: &str) -> ReportInput {
    ReportInput {
        pull_request_url: Some(url.to_string()),
        client: None,
        client_session_id: None,
        ..success_input(revisions)
    }
}

#[tokio::test]
async fn flagged_type_requires_a_pull_request_url_on_execute_success() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    flag_type(&f).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let err = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.finding_rev]),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "pull_request_url",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn flagged_execute_report_with_url_succeeds_and_stores_it() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    flag_type(&f).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let session = report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input_with_url(vec![f.finding_rev], "https://example.com/pr/42"),
    )
    .await
    .unwrap()
    .into_inner();
    assert_eq!(session.pull_request_url, "https://example.com/pr/42");
    let stored: String = sqlx::query_scalar("SELECT pull_request_url FROM sessions WHERE id = ?1")
        .bind(session.id.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(stored, "https://example.com/pr/42");
}

#[tokio::test]
async fn flagged_type_leaves_failed_and_plan_reports_alone() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    flag_type(&f).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    report(&f, &f.owner, claim_id, &token, failed_input())
        .await
        .unwrap();

    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    flag_type(&f).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    select_plan(&f, f.plan_rev).await;
    report(
        &f,
        &f.owner,
        claim_id,
        &token,
        success_input(vec![f.plan_rev]),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn invalid_pull_request_url_is_rejected() {
    for url in [
        "ftp://example.com/pr/42",
        "https://user:secret@example.com/pr/42",
        "not a url",
    ] {
        let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
        let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
        let err = report(
            &f,
            &f.owner,
            claim_id,
            &token,
            success_input_with_url(vec![f.finding_rev], url),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(
                err,
                DomainError::Validation {
                    field: "pull_request_url",
                    ..
                }
            ),
            "{url} must be rejected"
        );
        assert_eq!(claim_status(&f, claim_id).await, "active");
    }
}

#[tokio::test]
async fn output_kind_error_wins_over_the_pull_request_requirement() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    flag_type(&f).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    for input in [
        success_input(Vec::new()),
        success_input_with_url(Vec::new(), ""),
    ] {
        let err = report(&f, &f.owner, claim_id, &token, input)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            DomainError::Validation {
                field: "document_revision_ids",
                ..
            }
        ));
    }
}

#[tokio::test]
async fn execute_report_success_stores_learnings_exactly_as_sent() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let mut input = success_input(vec![f.finding_rev]);
    input.learnings = Some("  mind the gap  ".into());
    let session = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap()
        .into_inner();
    assert_eq!(session.learnings, "  mind the gap  ");
    let stored: String = sqlx::query_scalar("SELECT learnings FROM sessions WHERE id = ?1")
        .bind(session.id.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(stored, "  mind the gap  ");
}

#[tokio::test]
async fn report_learnings_bound_and_blank_rules() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    // 4,001 characters are refused, and the claim survives to retry.
    let mut input = success_input(vec![f.finding_rev]);
    input.learnings = Some("x".repeat(4_001));
    let err = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "learnings",
            ..
        }
    ));
    // Blank after trimming is refused.
    let mut input = success_input(vec![f.finding_rev]);
    input.learnings = Some("  \n\t ".into());
    let err = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "learnings",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
    // 4,000 multi-byte characters are accepted, counted in characters.
    let mut input = success_input(vec![f.finding_rev]);
    input.learnings = Some("\u{1F4A5}".repeat(4_000));
    let session = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap()
        .into_inner();
    assert_eq!(session.learnings.chars().count(), 4_000);
}

#[tokio::test]
async fn report_with_empty_learnings_stores_none() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let mut input = success_input(vec![f.finding_rev]);
    input.learnings = Some(String::new());
    let session = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap()
        .into_inner();
    assert_eq!(session.learnings, "");
}

#[tokio::test]
async fn failed_report_with_learnings_is_422() {
    let f = fixture(false, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Execute).await;
    let mut input = failed_input();
    input.learnings = Some("what went wrong".into());
    let err = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "learnings",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}

#[tokio::test]
async fn plan_report_with_learnings_is_422() {
    let f = fixture(true, ReviewPolicy::None, ReviewPolicy::None).await;
    let (claim_id, token) = claim(&f, ClaimPhase::Plan).await;
    let mut input = success_input(vec![f.plan_rev]);
    input.learnings = Some("plan notes".into());
    let err = report(&f, &f.owner, claim_id, &token, input)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "learnings",
            ..
        }
    ));
    assert_eq!(claim_status(&f, claim_id).await, "active");
}
