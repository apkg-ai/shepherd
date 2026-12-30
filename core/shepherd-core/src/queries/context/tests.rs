use std::sync::Arc;

use chrono::TimeDelta;

use uuid::Uuid;

use super::*;
use crate::commands::CommandContext;
use crate::model::{
    Actor, ActorKind, Clock, DependencyCreate, Document, DocumentCreate, DocumentKind,
    DocumentOwner, EpicCreate, EpicId, GoalCreate, ProjectCreate, ReviewPolicy, SelectPlanInput,
    TaskCreate, TestClock,
};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{seed_claim, seed_submission, store_options, test_clock};

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
    project: ProjectId,
    epic: EpicId,
    task: TaskId,
    sibling: TaskId,
    stale: TaskId,
}

fn ctx(actor: &Actor, clock: &TestClock, expected_revision: Option<i64>) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: crate::model::CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision,
    }
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = Actor {
        id: crate::model::ActorId::generate(clock.now()),
        kind: ActorKind::Human,
        label: "owner".into(),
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
                name: "P".into(),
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
                title: "G".into(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    clock.advance(TimeDelta::milliseconds(2));
    let epic = store
        .create_epic(
            ctx(&owner, &clock, None),
            project,
            goal,
            EpicCreate {
                title: "E".into(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let mut tasks = Vec::new();
    for title in ["T1", "T2", "T3"] {
        clock.advance(TimeDelta::milliseconds(2));
        tasks.push(
            store
                .create_task(
                    ctx(&owner, &clock, None),
                    project,
                    epic,
                    TaskCreate {
                        title: title.into(),
                        type_key: "code".into(),
                        planning_required: Some(true),
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .value
                .id,
        );
    }
    let stale = tasks.pop().unwrap();
    let sibling = tasks.pop().unwrap();
    let task = tasks.pop().unwrap();
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
        project,
        epic,
        task,
        sibling,
        stale,
    }
}

async fn create_document(
    f: &Fixture,
    owner: DocumentOwner,
    kind: DocumentKind,
    body: &str,
) -> Document {
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .create_document(
            ctx(&f.owner, &f.clock, None),
            f.project,
            DocumentCreate {
                owner,
                kind,
                title: format!("{} doc", kind.as_str()),
                body: body.into(),
                links: Vec::new(),
            },
            "doc-hash",
        )
        .await
        .unwrap()
        .into_inner()
}

#[tokio::test]
async fn context_assembles_every_section_from_one_snapshot() {
    let f = fixture().await;

    // Pinned plan: select the first revision, then move the latest on.
    let plan = create_document(&f, DocumentOwner::Task(f.task), DocumentKind::Plan, "v1").await;
    let pinned = plan.latest_revision_id.as_uuid();
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .create_document_revision(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            plan.id,
            crate::model::RevisionCreate {
                body: "v2".into(),
                links: Vec::new(),
            },
            "rev-hash",
        )
        .await
        .unwrap();
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            f.task,
            SelectPlanInput {
                document_revision_id: pinned,
            },
        )
        .await
        .unwrap();

    // Scoped documents: project- and this-epic-owned only.
    let brief = create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Brief,
        "b",
    )
    .await;
    let note = create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;

    // Seeded history rows: one submission (with its session) and a review.
    let now_text = format_ts(&f.clock.now());
    let submission =
        seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
    sqlx::query(
        "INSERT INTO reviews (id, submission_id, actor_id, decision, reason, created_at) \
             VALUES (?1, ?2, ?3, 'approve', 'fine', ?4)",
    )
    .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind(&submission)
    .bind(f.owner.id.to_string())
    .bind(&now_text)
    .execute(f.store.pool())
    .await
    .unwrap();

    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            f.project,
            DependencyCreate::Task {
                dependent_id: f.task,
                prerequisite_id: f.sibling,
            },
        )
        .await
        .unwrap();

    // Sibling awareness: one live claim, one expired, one on the task itself.
    let live_until = format_ts(&(f.clock.now() + TimeDelta::seconds(300)));
    let lapsed = format_ts(&(f.clock.now() - TimeDelta::seconds(1)));
    let live = seed_claim(
        f.store.pool(),
        f.sibling,
        f.owner.id,
        "execute",
        "active",
        &now_text,
        &live_until,
    )
    .await;
    seed_claim(
        f.store.pool(),
        f.stale,
        f.owner.id,
        "plan",
        "active",
        &now_text,
        &lapsed,
    )
    .await;
    seed_claim(
        f.store.pool(),
        f.task,
        f.owner.id,
        "execute",
        "active",
        &now_text,
        &live_until,
    )
    .await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();

    assert_eq!(bundle.task.task.id, f.task);
    assert_eq!(bundle.epic.epic.id, f.epic);
    assert_eq!(bundle.task.selected_plan_revision_ids, vec![pinned]);
    assert_eq!(bundle.selected_plan.len(), 1);
    assert_eq!(bundle.selected_plan[0].body, "v1");
    let document_ids: Vec<Uuid> = bundle
        .documents
        .iter()
        .map(|revision| revision.document_id.as_uuid())
        .collect();
    assert_eq!(document_ids, vec![note.id.as_uuid(), brief.id.as_uuid()]);
    assert_eq!(bundle.submissions.len(), 1);
    assert_eq!(bundle.reviews.len(), 1);
    assert_eq!(bundle.reviews[0].reason, "fine");
    assert_eq!(bundle.sessions.len(), 1);
    assert_eq!(bundle.sibling_claims.len(), 1);
    assert_eq!(bundle.sibling_claims[0].id.to_string(), live);
    assert_eq!(bundle.dependencies.len(), 1);
    assert_eq!(bundle.dependencies[0].level, DependencyLevel::Task);
    assert!(!bundle.truncated);
    assert!(bundle.continuation_paths.is_empty());
}

#[tokio::test]
async fn context_truncates_by_bytes_with_continuation_paths() {
    let f = fixture().await;
    for _ in 0..5 {
        create_document(
            &f,
            DocumentOwner::Epic(f.epic),
            DocumentKind::Note,
            &"x".repeat(60_000),
        )
        .await;
    }

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.truncated);
    assert_eq!(bundle.documents.len(), 4, "budget keeps the newest four");
    assert_eq!(
        bundle.continuation_paths,
        vec![
            format!(
                "/api/v1/projects/{}/documents?owner_kind=project&owner_id={}",
                f.project, f.project
            ),
            format!(
                "/api/v1/projects/{}/documents?owner_kind=epic&owner_id={}",
                f.project, f.epic
            ),
        ]
    );
}

#[tokio::test]
async fn context_rejects_unknown_task_and_oversized_mandatory_plan() {
    let f = fixture().await;
    let unknown = TaskId::generate(f.clock.now());
    assert!(matches!(
        f.store
            .get_task_context(&f.project, &unknown, &f.owner)
            .await,
        Err(DomainError::NotFound)
    ));

    // 65,536 four-byte characters: the plan alone fills the 256 KiB budget.
    let plan = create_document(
        &f,
        DocumentOwner::Task(f.task),
        DocumentKind::Plan,
        &"\u{1F4A5}".repeat(65_536),
    )
    .await;
    let revision = plan.latest_revision_id.as_uuid();
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            f.task,
            SelectPlanInput {
                document_revision_id: revision,
            },
        )
        .await
        .unwrap();

    let err = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap_err();
    match err {
        DomainError::ContextTooLarge { continuation } => {
            assert_eq!(
                continuation,
                format!(
                    "/api/v1/projects/{}/document-revisions/{revision}",
                    f.project
                )
            );
        }
        other => panic!("expected ContextTooLarge, got {other:?}"),
    }
}

// Selects a plan revision sized to leave roughly `gap` budget bytes after
// mandatory content: a baseline bundle pins the exact size because a
// four-byte body character grows mandatory by four bytes.
async fn resize_selected_plan_to_gap(f: &Fixture, gap: usize) -> Uuid {
    let plan = create_document(f, DocumentOwner::Task(f.task), DocumentKind::Plan, "p").await;
    let first = plan.latest_revision_id.as_uuid();
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            f.task,
            SelectPlanInput {
                document_revision_id: first,
            },
        )
        .await
        .unwrap();
    let baseline = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let mandatory_of = |bundle: &ContextBundle| -> usize {
        let mut total = measured(&mandatory_json(
            &bundle.task,
            &bundle.epic,
            &bundle.goal,
            &bundle.project,
        ))
        .unwrap();
        for plan_revision in &bundle.selected_plan {
            total += measured(plan_revision).unwrap() + 1;
        }
        total
    };
    let baseline_mandatory = mandatory_of(&baseline);
    let chars = (CONTEXT_BUDGET_BYTES - gap).saturating_sub(baseline_mandatory) / 4;
    f.clock.advance(TimeDelta::milliseconds(2));
    let second = f
        .store
        .create_document_revision(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            plan.id,
            crate::model::RevisionCreate {
                body: "\u{1F4A5}".repeat(chars),
                links: Vec::new(),
            },
            "resize-hash",
        )
        .await
        .unwrap()
        .into_inner();
    let task_revision: i64 = sqlx::query_scalar("SELECT revision FROM tasks WHERE id = ?1")
        .bind(f.task.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(task_revision)),
            f.project,
            f.task,
            SelectPlanInput {
                document_revision_id: second.id.as_uuid(),
            },
        )
        .await
        .unwrap();
    second.id.as_uuid()
}

#[tokio::test]
async fn context_saturation_window_fails_closed_when_paths_cannot_fit() {
    let f = fixture().await;
    // Cut paths for sessions, submissions and both document owners
    // outsize a ~300-byte gap below the budget.
    let now_text = format_ts(&f.clock.now());
    seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
    create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
    let revision = resize_selected_plan_to_gap(&f, 300).await;

    let err = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap_err();
    match err {
        DomainError::ContextTooLarge { continuation } => {
            assert_eq!(
                continuation,
                format!(
                    "/api/v1/projects/{}/document-revisions/{revision}",
                    f.project
                )
            );
        }
        other => panic!("expected ContextTooLarge, got {other:?}"),
    }
}

#[tokio::test]
async fn context_saturation_window_without_optional_content_stays_untruncated() {
    let f = fixture().await;
    resize_selected_plan_to_gap(&f, 300).await;
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(!bundle.truncated);
    assert!(bundle.continuation_paths.is_empty());
}

#[tokio::test]
async fn context_saturation_window_charges_exact_path_bytes() {
    let f = fixture().await;
    let now_text = format_ts(&f.clock.now());
    seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
    create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
    let revision = resize_selected_plan_to_gap(&f, 550).await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert_eq!(bundle.selected_plan[0].id.as_uuid(), revision);
    assert!(bundle.truncated);
    assert!(bundle.sessions.is_empty());
    assert!(bundle.submissions.is_empty());
    assert!(bundle.documents.is_empty());
    let prefix = format!("/api/v1/projects/{}", f.project);
    assert_eq!(
        bundle.continuation_paths,
        vec![
            format!("{prefix}/tasks/{}/sessions", f.task),
            format!("{prefix}/submissions?task_id={}", f.task),
            format!(
                "{prefix}/documents?owner_kind=project&owner_id={}",
                f.project
            ),
            format!("{prefix}/documents?owner_kind=epic&owner_id={}", f.epic),
        ]
    );
    let mut mandatory = measured(&mandatory_json(
        &bundle.task,
        &bundle.epic,
        &bundle.goal,
        &bundle.project,
    ))
    .unwrap();
    for plan_revision in &bundle.selected_plan {
        mandatory += measured(plan_revision).unwrap() + 1;
    }
    let paths_cost: usize = bundle
        .continuation_paths
        .iter()
        .map(|path| path.len() + 2)
        .sum::<usize>()
        + bundle.continuation_paths.len()
        - 1;
    assert!(
        mandatory + paths_cost <= CONTEXT_BUDGET_BYTES,
        "wire budget invariant"
    );
}

/// Every non-empty section cuts, the learnings path among them, in priority
/// order; the gap leaves room for the exact path set but no item.
#[tokio::test]
async fn context_saturation_window_emits_the_learnings_path_in_priority_order() {
    let f = fixture().await;
    let now_text = format_ts(&f.clock.now());
    seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
    create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
    seed_learning(&f, f.sibling, "accepted", "notes").await;
    resize_selected_plan_to_gap(&f, 650).await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.truncated);
    assert!(bundle.sessions.is_empty());
    assert!(bundle.submissions.is_empty());
    assert!(bundle.epic_learnings.is_empty());
    assert!(bundle.documents.is_empty());
    let prefix = format!("/api/v1/projects/{}", f.project);
    assert_eq!(
        bundle.continuation_paths,
        vec![
            format!("{prefix}/tasks/{}/sessions", f.task),
            format!("{prefix}/submissions?task_id={}", f.task),
            format!("{prefix}/epics/{}/learnings", f.epic),
            format!(
                "{prefix}/documents?owner_kind=project&owner_id={}",
                f.project
            ),
            format!("{prefix}/documents?owner_kind=epic&owner_id={}", f.epic),
        ]
    );
    assert_wire_budget_invariant(&bundle);
}

/// Same build in the reserve branch: the worst-case reserve, learnings path
/// included, is what keeps the session item out.
#[tokio::test]
async fn context_reserve_branch_charges_the_learnings_path() {
    let f = fixture().await;
    let now_text = format_ts(&f.clock.now());
    seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
    create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
    seed_learning(&f, f.sibling, "accepted", "notes").await;
    resize_selected_plan_to_gap(&f, 1135).await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.truncated);
    assert!(bundle.sessions.is_empty());
    assert!(bundle.submissions.is_empty());
    assert!(bundle.epic_learnings.is_empty());
    assert!(bundle.documents.is_empty());
    let prefix = format!("/api/v1/projects/{}", f.project);
    assert_eq!(
        bundle.continuation_paths,
        vec![
            format!("{prefix}/tasks/{}/sessions", f.task),
            format!("{prefix}/submissions?task_id={}", f.task),
            format!("{prefix}/epics/{}/learnings", f.epic),
            format!(
                "{prefix}/documents?owner_kind=project&owner_id={}",
                f.project
            ),
            format!("{prefix}/documents?owner_kind=epic&owner_id={}", f.epic),
        ]
    );
    assert_wire_budget_invariant(&bundle);
}

/// With a learning in the epic the exact path set outgrows the gap, so the
/// context must fail closed rather than emit an over-budget bundle.
#[tokio::test]
async fn context_fails_closed_when_the_learnings_path_cannot_fit() {
    let f = fixture().await;
    let now_text = format_ts(&f.clock.now());
    seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
    create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
    seed_learning(&f, f.sibling, "accepted", "notes").await;
    let revision = resize_selected_plan_to_gap(&f, 530).await;

    let err = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap_err();
    match err {
        DomainError::ContextTooLarge { continuation } => {
            assert_eq!(
                continuation,
                format!(
                    "/api/v1/projects/{}/document-revisions/{revision}",
                    f.project
                )
            );
        }
        other => panic!("expected ContextTooLarge, got {other:?}"),
    }
}

fn assert_wire_budget_invariant(bundle: &ContextBundle) {
    let mut mandatory = measured(&mandatory_json(
        &bundle.task,
        &bundle.epic,
        &bundle.goal,
        &bundle.project,
    ))
    .unwrap();
    for plan_revision in &bundle.selected_plan {
        mandatory += measured(plan_revision).unwrap() + 1;
    }
    let paths_cost: usize = bundle
        .continuation_paths
        .iter()
        .map(|path| path.len() + 2)
        .sum::<usize>()
        + bundle.continuation_paths.len()
        - 1;
    assert!(
        mandatory + paths_cost <= CONTEXT_BUDGET_BYTES,
        "wire budget invariant"
    );
}

#[tokio::test]
async fn context_and_its_views_come_from_the_callers_snapshot() {
    let f = fixture().await;
    let before = f
        .store
        .task_view(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let mut tx = f.store.read_transaction().await.unwrap();
    // The first read pins the WAL snapshot.
    sqlx::query("SELECT count(*) FROM tasks")
        .fetch_one(&mut *tx)
        .await
        .unwrap();

    f.store
        .block_task(
            ctx(&f.owner, &f.clock, Some(before.task.revision.value())),
            f.project,
            f.task,
            "lands after the snapshot".into(),
        )
        .await
        .unwrap();

    let bundle = task_context(&mut tx, &f.project, &f.task, &f.owner, f.clock.now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(bundle.task.task.revision, before.task.revision);
    assert!(bundle.task.task.block.is_none());
    assert_eq!(bundle.task.eligibility, before.eligibility);

    let after = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(after.task.task.block.is_some());
    assert_ne!(after.task.eligibility, before.eligibility);
}

#[tokio::test]
async fn context_carries_the_task_types_pull_request_flag() {
    let f = fixture().await;
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(!bundle.pull_request_required);

    sqlx::query(
        "UPDATE task_types SET requires_pull_request = 1 \
         WHERE project_id = ?1 AND key = 'code'",
    )
    .bind(f.project.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.pull_request_required);
}

#[tokio::test]
async fn context_sessions_carry_the_reported_client_session() {
    let f = fixture().await;
    let revision: i64 = sqlx::query_scalar("SELECT revision FROM tasks WHERE id = ?1")
        .bind(f.task.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    let grant = f
        .store
        .claim_task(
            ctx(&f.owner, &f.clock, Some(revision)),
            f.project,
            f.task,
            crate::model::ClaimInput {
                phase: ClaimPhase::Plan,
                submission_id: None,
                ttl_seconds: None,
            },
            "claim-hash",
        )
        .await
        .unwrap()
        .into_inner();
    f.store
        .report_claim(
            ctx(&f.owner, &f.clock, None),
            f.project,
            grant.claim.id,
            &grant.lease_token,
            crate::model::ReportInput {
                outcome: SessionOutcome::Failed,
                summary: "attempt failed".into(),
                failure_reason: "boom".into(),
                pull_request_url: None,
                client: Some("vibe".into()),
                client_session_id: Some("01994a00-0000-7000-8000-000000000001".into()),
                learnings: None,
                document_revision_ids: Vec::new(),
                links: serde_json::json!([]),
            },
            "report-hash",
        )
        .await
        .unwrap();

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert_eq!(bundle.sessions.len(), 1);
    assert_eq!(bundle.sessions[0].client, "vibe");
    assert_eq!(
        bundle.sessions[0].client_session_id,
        "01994a00-0000-7000-8000-000000000001"
    );
}

#[tokio::test]
async fn measured_skeleton_names_every_contract_field() {
    let f = fixture().await;
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let skeleton = mandatory_json(&bundle.task, &bundle.epic, &bundle.goal, &bundle.project);
    let mut measured: Vec<&String> = skeleton.as_object().unwrap().keys().collect();
    let contract: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../plan/contracts/openapi.yaml"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut declared: Vec<&String> =
        contract["components"]["schemas"]["ContextBundle"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
    measured.sort();
    declared.sort();
    assert_eq!(measured, declared);
}

/// Direct-SQL session + work submission fixture carrying learnings.
async fn seed_learning(f: &Fixture, task: TaskId, status: &str, learnings: &str) -> String {
    let now_text = format_ts(&f.clock.now());
    let session = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
    let id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
    let mut tx = f.store.pool().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, started_at, ended_at, \
         outcome, summary, failure_reason, document_revision_ids, links, learnings) \
         VALUES (?1, ?2, ?5, ?3, 'execute', ?4, ?4, 'succeeded', '', '', '[]', '[]', ?6)",
    )
    .bind(&session)
    .bind(task.to_string())
    .bind(f.owner.id.to_string())
    .bind(&now_text)
    .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind(learnings)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO submissions (id, revision, created_at, updated_at, task_id, kind, \
         producer_id, document_revision_ids, session_id, policy, status, \
         created_context_revision) VALUES (?1, 1, ?2, ?2, ?3, 'work', ?4, '[]', ?5, 'human', ?6, 1)",
    )
    .bind(&id)
    .bind(&now_text)
    .bind(task.to_string())
    .bind(f.owner.id.to_string())
    .bind(&session)
    .bind(status)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    session
}

#[tokio::test]
async fn context_lists_the_epics_accepted_learnings_newest_first() {
    let f = fixture().await;
    // A pending submission contributes nothing.
    seed_learning(&f, f.sibling, "pending", "pending notes").await;
    f.clock.advance(TimeDelta::milliseconds(2));
    let older = seed_learning(&f, f.sibling, "accepted", "older notes").await;
    f.clock.advance(TimeDelta::milliseconds(2));
    let newer = seed_learning(&f, f.sibling, "accepted", "newer notes").await;
    f.clock.advance(TimeDelta::milliseconds(2));
    // The context task's own learnings are excluded.
    seed_learning(&f, f.task, "accepted", "own notes").await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let bodies: Vec<&str> = bundle
        .epic_learnings
        .iter()
        .map(|learning| learning.body.as_str())
        .collect();
    assert_eq!(bodies, vec!["newer notes", "older notes"]);
    let first = &bundle.epic_learnings[0];
    assert_eq!(first.session_id.to_string(), newer);
    assert_ne!(first.session_id.to_string(), older);
    assert_eq!(first.task_id, f.sibling);
    assert_eq!(first.actor_id, f.owner.id);
    assert!(!bundle.truncated);
    assert!(bundle.continuation_paths.is_empty());
}

#[tokio::test]
async fn context_learnings_come_from_the_accepted_attempt_only() {
    let f = fixture().await;
    // A rejected attempt also has a succeeded execute session with learnings.
    seed_learning(&f, f.sibling, "rejected", "rejected attempt notes").await;
    f.clock.advance(TimeDelta::milliseconds(2));
    seed_learning(&f, f.sibling, "accepted", "rework notes").await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let bodies: Vec<&str> = bundle
        .epic_learnings
        .iter()
        .map(|learning| learning.body.as_str())
        .collect();
    assert_eq!(bodies, vec!["rework notes"]);
}

#[tokio::test]
async fn context_learnings_never_cross_epics() {
    let f = fixture().await;
    let goal: String = sqlx::query_scalar("SELECT goal_id FROM epics WHERE id = ?1")
        .bind(f.epic.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    let goal = crate::model::GoalId::from_uuid(goal.parse().unwrap());
    let other_epic = f
        .store
        .create_epic(
            ctx(&f.owner, &f.clock, None),
            f.project,
            goal,
            EpicCreate {
                title: "E2".into(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let other_task = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            f.project,
            other_epic,
            TaskCreate {
                title: "T4".into(),
                type_key: "code".into(),
                planning_required: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    seed_learning(&f, other_task, "accepted", "other epic notes").await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.epic_learnings.is_empty());
}

#[tokio::test]
async fn context_memory_off_means_no_learnings_and_no_path() {
    let f = fixture().await;
    seed_learning(&f, f.sibling, "accepted", "notes").await;
    let before = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert_eq!(before.epic_learnings.len(), 1);

    sqlx::query(
        "UPDATE projects SET settings = json_set(settings, '$.memory', json('false')) \
         WHERE id = ?1",
    )
    .bind(f.project.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let after = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(after.epic_learnings.is_empty());
    assert!(!after.truncated);
    assert!(after.continuation_paths.is_empty());
    // Nothing else changes.
    assert_eq!(after.sessions.len(), before.sessions.len());
    assert_eq!(after.submissions.len(), before.submissions.len());
    assert_eq!(after.reviews.len(), before.reviews.len());
    assert_eq!(after.documents.len(), before.documents.len());
    assert_eq!(after.sibling_claims.len(), before.sibling_claims.len());
    assert_eq!(after.dependencies.len(), before.dependencies.len());
}

#[tokio::test]
async fn context_budget_cut_emits_the_learnings_continuation_path() {
    let f = fixture().await;
    seed_learning(&f, f.sibling, "accepted", "notes").await;
    // Leave fewer bytes than one learning item after the worst-case reserve.
    resize_selected_plan_to_gap(&f, 800).await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.truncated);
    assert!(bundle.epic_learnings.is_empty());
    assert_eq!(
        bundle.continuation_paths,
        vec![format!(
            "/api/v1/projects/{}/epics/{}/learnings",
            f.project, f.epic
        )]
    );
}

#[tokio::test]
async fn context_learnings_contribute_immediately_under_policy_none() {
    let f = fixture().await;
    let task = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            f.project,
            f.epic,
            TaskCreate {
                title: "W".into(),
                type_key: "code".into(),
                planning_required: Some(false),
                plan_review: Some(ReviewPolicy::None),
                work_review: Some(ReviewPolicy::None),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let finding = create_document(
        &f,
        DocumentOwner::Task(task),
        DocumentKind::Finding,
        "evidence",
    )
    .await;
    let revision: i64 = sqlx::query_scalar("SELECT revision FROM tasks WHERE id = ?1")
        .bind(task.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    let grant = f
        .store
        .claim_task(
            ctx(&f.owner, &f.clock, Some(revision)),
            f.project,
            task,
            crate::model::ClaimInput {
                phase: ClaimPhase::Execute,
                submission_id: None,
                ttl_seconds: None,
            },
            "claim-hash",
        )
        .await
        .unwrap()
        .into_inner();
    f.store
        .report_claim(
            ctx(&f.owner, &f.clock, None),
            f.project,
            grant.claim.id,
            &grant.lease_token,
            crate::model::ReportInput {
                outcome: SessionOutcome::Succeeded,
                summary: "done".into(),
                failure_reason: String::new(),
                pull_request_url: None,
                client: None,
                client_session_id: None,
                learnings: Some("inline notes".into()),
                document_revision_ids: vec![finding.latest_revision_id.as_uuid()],
                links: serde_json::json!([]),
            },
            "report-hash",
        )
        .await
        .unwrap();

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let bodies: Vec<&str> = bundle
        .epic_learnings
        .iter()
        .map(|learning| learning.body.as_str())
        .collect();
    assert_eq!(bodies, vec!["inline notes"]);
    assert_eq!(bundle.epic_learnings[0].task_id, task);
}

#[tokio::test]
async fn measured_settings_name_every_contract_field() {
    let f = fixture().await;
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    let skeleton = mandatory_json(&bundle.task, &bundle.epic, &bundle.goal, &bundle.project);
    let mut measured: Vec<&String> = skeleton["project"]["settings"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    let contract: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../plan/contracts/openapi.yaml"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut declared: Vec<&String> =
        contract["components"]["schemas"]["ProjectSettings"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
    measured.sort();
    declared.sort();
    assert_eq!(measured, declared);
}

async fn append_revision(f: &Fixture, document: &Document, expected: i64, body: &str) {
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .create_document_revision(
            ctx(&f.owner, &f.clock, Some(expected)),
            f.project,
            document.id,
            crate::model::RevisionCreate {
                body: body.into(),
                links: Vec::new(),
            },
            "append-hash",
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn context_memory_holds_the_latest_revision_and_stays_out_of_documents() {
    let f = fixture().await;
    let memory = create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Memory,
        "v1",
    )
    .await;
    let note = create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Note,
        "note",
    )
    .await;

    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert_eq!(bundle.memory.len(), 1);
    assert_eq!(bundle.memory[0].body, "v1");
    let listed: Vec<Uuid> = bundle
        .documents
        .iter()
        .map(|revision| revision.document_id.as_uuid())
        .collect();
    assert!(listed.contains(&note.id.as_uuid()));
    assert!(
        !listed.contains(&memory.id.as_uuid()),
        "the memory document is never listed in documents"
    );

    // A second revision replaces the memory content.
    append_revision(&f, &memory, 1, "v2").await;
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert_eq!(bundle.memory.len(), 1);
    assert_eq!(bundle.memory[0].number, 2);
    assert_eq!(bundle.memory[0].body, "v2");
    assert!(
        bundle
            .documents
            .iter()
            .all(|revision| revision.document_id != memory.id)
    );
}

#[tokio::test]
async fn context_memory_off_empties_the_section() {
    let f = fixture().await;
    let memory = create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Memory,
        "v1",
    )
    .await;
    // Turn the setting off; the document stays but the section empties.
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .update_project(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            crate::model::ProjectPatch {
                settings: Some(crate::model::ProjectSettings {
                    memory: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.memory.is_empty());
    assert!(
        bundle
            .documents
            .iter()
            .all(|revision| revision.document_id != memory.id)
    );
}

#[tokio::test]
async fn context_memory_survives_the_budget_cut_of_newer_documents() {
    let f = fixture().await;
    let memory = create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Memory,
        "m",
    )
    .await;
    for _ in 0..5 {
        create_document(
            &f,
            DocumentOwner::Epic(f.epic),
            DocumentKind::Note,
            &"x".repeat(60_000),
        )
        .await;
    }
    let bundle = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap();
    assert!(bundle.truncated);
    assert_eq!(bundle.memory.len(), 1);
    assert_eq!(bundle.memory[0].document_id, memory.id);
    assert!(
        bundle
            .documents
            .iter()
            .all(|revision| revision.document_id != memory.id)
    );
}

#[tokio::test]
async fn context_oversized_mandatory_names_the_larger_revision() {
    // A huge memory over a small selected plan names the memory revision.
    let f = fixture().await;
    let plan = create_document(&f, DocumentOwner::Task(f.task), DocumentKind::Plan, "p").await;
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            f.task,
            SelectPlanInput {
                document_revision_id: plan.latest_revision_id.as_uuid(),
            },
        )
        .await
        .unwrap();
    let memory = create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Memory,
        &"\u{1F4A5}".repeat(65_536),
    )
    .await;
    let err = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap_err();
    match err {
        DomainError::ContextTooLarge { continuation } => {
            assert_eq!(
                continuation,
                format!(
                    "/api/v1/projects/{}/document-revisions/{}",
                    f.project,
                    memory.latest_revision_id.as_uuid()
                )
            );
        }
        other => panic!("expected ContextTooLarge, got {other:?}"),
    }

    // A huge plan over a small memory still names the plan revision.
    let f = fixture().await;
    create_document(
        &f,
        DocumentOwner::Project(f.project),
        DocumentKind::Memory,
        "m",
    )
    .await;
    let plan = create_document(
        &f,
        DocumentOwner::Task(f.task),
        DocumentKind::Plan,
        &"\u{1F4A5}".repeat(65_536),
    )
    .await;
    f.clock.advance(TimeDelta::milliseconds(2));
    f.store
        .select_task_plan(
            ctx(&f.owner, &f.clock, Some(1)),
            f.project,
            f.task,
            SelectPlanInput {
                document_revision_id: plan.latest_revision_id.as_uuid(),
            },
        )
        .await
        .unwrap();
    let err = f
        .store
        .get_task_context(&f.project, &f.task, &f.owner)
        .await
        .unwrap_err();
    match err {
        DomainError::ContextTooLarge { continuation } => {
            assert_eq!(
                continuation,
                format!(
                    "/api/v1/projects/{}/document-revisions/{}",
                    f.project,
                    plan.latest_revision_id.as_uuid()
                )
            );
        }
        other => panic!("expected ContextTooLarge, got {other:?}"),
    }
}
