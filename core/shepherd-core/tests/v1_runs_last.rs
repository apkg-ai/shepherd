//! Runs-last eligibility (plan/04 FLOW-02) and the memory-task acceptance flow.

use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use shepherd_core::commands::CommandContext;
use shepherd_core::model::{
    Actor, ActorId, ActorKind, ClaimInput, ClaimPhase, Clock, CommandId, DocumentCreate,
    DocumentKind, DocumentOwner, EpicCreate, EpicId, EpicStatus, GoalCreate, ProjectCreate,
    ProjectId, ProjectSettings, ReportInput, ReviewDecision, ReviewInput, SessionOutcome, Task,
    TaskCreate, TaskId, TaskStatus, TestClock,
};
use shepherd_core::queries::{ListParams, WorkFilters, WorkPhase};
use shepherd_core::storage::rows::insert_actor;
use shepherd_core::storage::{Store, open, testing};
use uuid::Uuid;

struct Setup {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
}

fn actor(now: DateTime<Utc>, kind: ActorKind, label: &str) -> Actor {
    Actor {
        id: ActorId::generate(now),
        kind,
        label: label.to_string(),
        revoked: false,
        created_at: now,
    }
}

async fn register(store: &Store, actor: &Actor) {
    let inserted = actor.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &inserted).await }))
        .await
        .unwrap();
}

fn ctx(actor: &Actor, now: DateTime<Utc>, expected_revision: Option<i64>) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(now),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision,
    }
}

async fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    let store = open(testing::store_options(
        dir.path(),
        "shepherd.db",
        clock.clone(),
    ))
    .await
    .unwrap();
    let owner = actor(clock.now(), ActorKind::Human, "owner");
    register(&store, &owner).await;
    Setup {
        _dir: dir,
        clock,
        store,
        owner,
    }
}

async fn create_project(s: &Setup, memory: bool) -> ProjectId {
    s.store
        .create_project(
            ctx(&s.owner, s.clock.now(), None),
            ProjectCreate {
                name: "P".to_string(),
                settings: Some(ProjectSettings {
                    memory,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id
}

async fn create_goal(s: &Setup, project: ProjectId) -> shepherd_core::model::GoalId {
    s.store
        .create_goal(
            ctx(&s.owner, s.clock.now(), None),
            project,
            GoalCreate {
                title: "G".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id
}

async fn create_epic(s: &Setup, project: ProjectId, goal: shepherd_core::model::GoalId) -> EpicId {
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .create_epic(
            ctx(&s.owner, s.clock.now(), None),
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
        .id
}

async fn create_task(
    s: &Setup,
    project: ProjectId,
    epic: EpicId,
    title: &str,
    type_key: &str,
) -> Task {
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .create_task(
            ctx(&s.owner, s.clock.now(), None),
            project,
            epic,
            TaskCreate {
                title: title.to_string(),
                type_key: type_key.to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
}

async fn mark_task_done(s: &Setup, task: TaskId) {
    sqlx::query("UPDATE tasks SET status = 'done', phase = 'complete' WHERE id = ?1")
        .bind(task.to_string())
        .execute(s.store.pool())
        .await
        .unwrap();
}

async fn work_ids(s: &Setup, project: &ProjectId, phase: WorkPhase) -> Vec<TaskId> {
    s.store
        .list_work(
            &s.owner,
            project,
            phase,
            &WorkFilters::default(),
            &ListParams::default(),
        )
        .await
        .unwrap()
        .items
        .iter()
        .map(|item| item.task.id)
        .collect()
}

async fn gate_codes(s: &Setup, project: ProjectId, task: TaskId) -> Vec<&'static str> {
    let view = s.store.task_view(&project, &task, &s.owner).await.unwrap();
    view.eligibility
        .reasons
        .iter()
        .map(|reason| reason.code.as_str())
        .collect()
}

#[tokio::test]
async fn runs_last_task_with_no_other_task_is_not_ready() {
    let s = setup().await;
    let project = create_project(&s, true).await;
    let goal = create_goal(&s, project).await;
    let epic = create_epic(&s, project, goal).await;
    // The epic's automatic memory task is its only task.
    let memory = work_ids(&s, &project, WorkPhase::Execute).await;
    assert!(memory.is_empty(), "no task is executable yet");
    let tasks = s
        .store
        .list_tasks(
            &project,
            &shepherd_core::queries::TaskListFilters {
                epic_id: Some(epic),
                ..Default::default()
            },
            &ListParams::default(),
        )
        .await
        .unwrap()
        .items;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].type_key, "memory");
    let codes = gate_codes(&s, project, tasks[0].id).await;
    assert_eq!(codes, ["runs_last"]);
}

#[tokio::test]
async fn runs_last_waits_for_open_tasks_then_readies_when_done() {
    let s = setup().await;
    let project = create_project(&s, true).await;
    let goal = create_goal(&s, project).await;
    let epic = create_epic(&s, project, goal).await;
    let memory = {
        let tasks = s
            .store
            .list_tasks(
                &project,
                &shepherd_core::queries::TaskListFilters {
                    epic_id: Some(epic),
                    ..Default::default()
                },
                &ListParams::default(),
            )
            .await
            .unwrap()
            .items;
        tasks[0].id
    };
    let code = create_task(&s, project, epic, "C", "code").await;

    // One open required task: the memory task waits.
    assert!(
        !work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&memory)
    );
    assert_eq!(gate_codes(&s, project, memory).await, ["runs_last"]);
    assert!(
        work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&code.id)
    );

    // Once the required task is done, the memory task is ready.
    mark_task_done(&s, code.id).await;
    assert!(
        work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&memory)
    );
    assert!(gate_codes(&s, project, memory).await.is_empty());
}

#[tokio::test]
async fn cancelled_unwaived_task_blocks_runs_last_until_waived() {
    let s = setup().await;
    let project = create_project(&s, true).await;
    let goal = create_goal(&s, project).await;
    let epic = create_epic(&s, project, goal).await;
    let done = create_task(&s, project, epic, "D", "code").await;
    mark_task_done(&s, done.id).await;
    let code = create_task(&s, project, epic, "C", "code").await;
    let memory = {
        let tasks = s
            .store
            .list_tasks(
                &project,
                &shepherd_core::queries::TaskListFilters {
                    epic_id: Some(epic),
                    ..Default::default()
                },
                &ListParams::default(),
            )
            .await
            .unwrap()
            .items;
        tasks.iter().find(|t| t.type_key == "memory").unwrap().id
    };

    // A cancelled but unwaived task still blocks.
    let revision = {
        let view = s
            .store
            .task_view(&project, &code.id, &s.owner)
            .await
            .unwrap();
        view.task.revision.value()
    };
    s.store
        .cancel_task(
            ctx(&s.owner, s.clock.now(), Some(revision)),
            project,
            code.id,
            "obsolete".to_string(),
        )
        .await
        .unwrap();
    assert!(
        !work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&memory)
    );
    assert_eq!(gate_codes(&s, project, memory).await, ["runs_last"]);

    // Waiving it leaves the done task as the required one: ready again.
    let revision = {
        let view = s
            .store
            .task_view(&project, &code.id, &s.owner)
            .await
            .unwrap();
        view.task.revision.value()
    };
    s.store
        .waive_task(
            ctx(&s.owner, s.clock.now(), Some(revision)),
            project,
            code.id,
            "not needed".to_string(),
        )
        .await
        .unwrap();
    assert!(
        work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&memory)
    );
}

#[tokio::test]
async fn two_runs_last_tasks_never_wait_for_each_other() {
    let s = setup().await;
    let project = create_project(&s, false).await;
    let goal = create_goal(&s, project).await;
    let epic = create_epic(&s, project, goal).await;
    let code = create_task(&s, project, epic, "C", "code").await;
    let first = create_task(&s, project, epic, "M1", "memory").await;
    let second = create_task(&s, project, epic, "M2", "memory").await;

    // Both runs-last tasks wait on the open code task, not on each other.
    assert!(
        !work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&first.id)
    );
    assert!(
        !work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&second.id)
    );
    mark_task_done(&s, code.id).await;
    let work = work_ids(&s, &project, WorkPhase::Execute).await;
    assert!(work.contains(&first.id));
    assert!(work.contains(&second.id));
}

#[tokio::test]
async fn runs_last_readiness_is_scoped_to_the_owning_epic() {
    let s = setup().await;
    let project = create_project(&s, false).await;
    let goal = create_goal(&s, project).await;
    let epic_a = create_epic(&s, project, goal).await;
    let epic_b = create_epic(&s, project, goal).await;
    // One execute batch holds both runs-last tasks: epic A's alone (no
    // required task, so no readiness row) and epic B's beside a done task.
    let memory_a = create_task(&s, project, epic_a, "M", "memory").await;
    let memory_b = create_task(&s, project, epic_b, "M", "memory").await;
    let other = create_task(&s, project, epic_b, "C", "code").await;
    mark_task_done(&s, other.id).await;

    let execute = work_ids(&s, &project, WorkPhase::Execute).await;
    assert!(!execute.contains(&memory_a.id));
    assert!(execute.contains(&memory_b.id));
    assert_eq!(gate_codes(&s, project, memory_a.id).await, ["runs_last"]);
}

// --- The memory-task acceptance flow (plan/04) ---

async fn claim(
    s: &Setup,
    who: &Actor,
    project: ProjectId,
    task: TaskId,
    phase: ClaimPhase,
) -> (Uuid, String) {
    s.clock.advance(TimeDelta::milliseconds(2));
    let revision = {
        let view = s.store.task_view(&project, &task, who).await.unwrap();
        view.task.revision.value()
    };
    let grant = s
        .store
        .claim_task(
            ctx(who, s.clock.now(), Some(revision)),
            project,
            task,
            ClaimInput {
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

async fn report_success(
    s: &Setup,
    who: &Actor,
    project: ProjectId,
    claim_id: Uuid,
    token: &str,
    revisions: Vec<Uuid>,
    learnings: Option<String>,
) {
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .report_claim(
            ctx(who, s.clock.now(), None),
            project,
            claim_id,
            token,
            ReportInput {
                outcome: SessionOutcome::Succeeded,
                summary: "done".into(),
                failure_reason: String::new(),
                pull_request_url: None,
                client: None,
                client_session_id: None,
                learnings,
                document_revision_ids: revisions,
                links: serde_json::json!([]),
            },
            "report-hash",
        )
        .await
        .unwrap();
}

async fn create_doc(
    s: &Setup,
    who: &Actor,
    project: ProjectId,
    owner: DocumentOwner,
    kind: DocumentKind,
    title: &str,
) -> shepherd_core::model::Document {
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .create_document(
            ctx(who, s.clock.now(), None),
            project,
            DocumentCreate {
                owner,
                kind,
                title: title.to_string(),
                body: "# body".to_string(),
                links: Vec::new(),
            },
            "doc-hash",
        )
        .await
        .unwrap()
        .into_inner()
}

async fn pending_submission_id(store: &Store, task: TaskId) -> Uuid {
    let id: String =
        sqlx::query_scalar("SELECT id FROM submissions WHERE task_id = ?1 AND status = 'pending'")
            .bind(task.to_string())
            .fetch_one(store.pool())
            .await
            .unwrap();
    id.parse().unwrap()
}

async fn approve_work(s: &Setup, project: ProjectId, task: TaskId) {
    let submission = pending_submission_id(&s.store, task).await;
    let revision: i64 = sqlx::query_scalar("SELECT revision FROM submissions WHERE id = ?1")
        .bind(submission.to_string())
        .fetch_one(s.store.pool())
        .await
        .unwrap();
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .review_submission(
            ctx(&s.owner, s.clock.now(), Some(revision)),
            project,
            submission,
            None,
            ReviewInput {
                decision: ReviewDecision::Approve,
                reason: "looks right".to_string(),
                claim_id: None,
            },
            "review-hash",
        )
        .await
        .unwrap();
}

async fn epic_status(s: &Setup, epic: EpicId) -> EpicStatus {
    let status: String = sqlx::query_scalar("SELECT status FROM epics WHERE id = ?1")
        .bind(epic.to_string())
        .fetch_one(s.store.pool())
        .await
        .unwrap();
    EpicStatus::parse(&status).unwrap()
}

#[tokio::test]
async fn memory_task_closes_the_epic_after_the_other_work_is_done() {
    let s = setup().await;
    let project = create_project(&s, true).await;
    let goal = create_goal(&s, project).await;
    let epic = create_epic(&s, project, goal).await;
    let agent = actor(s.clock.now(), ActorKind::Agent, "agent");
    register(&s.store, &agent).await;

    // 1. The epic holds its memory task plus the code task; neither the memory
    // task nor the epic is done, and the memory task is not executable yet.
    let code = create_task(&s, project, epic, "C", "code").await;
    let memory = {
        let tasks = s
            .store
            .list_tasks(
                &project,
                &shepherd_core::queries::TaskListFilters {
                    epic_id: Some(epic),
                    ..Default::default()
                },
                &ListParams::default(),
            )
            .await
            .unwrap()
            .items;
        tasks.iter().find(|t| t.type_key == "memory").unwrap().id
    };
    assert!(
        !work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&memory)
    );
    assert_eq!(epic_status(&s, epic).await, EpicStatus::Open);

    // 2. The code task's work is approved: the memory task becomes executable
    // and the epic is still open.
    let (claim_id, token) = claim(&s, &agent, project, code.id, ClaimPhase::Execute).await;
    let finding = create_doc(
        &s,
        &agent,
        project,
        DocumentOwner::Task(code.id),
        DocumentKind::Finding,
        "F",
    )
    .await;
    report_success(
        &s,
        &agent,
        project,
        claim_id,
        &token,
        vec![finding.latest_revision_id.as_uuid()],
        Some("code learnings".to_string()),
    )
    .await;
    approve_work(&s, project, code.id).await;
    assert!(
        work_ids(&s, &project, WorkPhase::Execute)
            .await
            .contains(&memory)
    );
    assert_ne!(epic_status(&s, epic).await, EpicStatus::Done);

    // 3. The memory task's context holds the epic's accepted learnings.
    let context = s
        .store
        .get_task_context(&project, &memory, &agent)
        .await
        .unwrap();
    assert_eq!(context.epic_learnings.len(), 1);
    assert_eq!(context.epic_learnings[0].body, "code learnings");
    assert!(context.memory.is_empty(), "no memory document yet");

    // 4. The memory task is executed and approved: it writes the project
    // memory, and the epic completes.
    let (claim_id, token) = claim(&s, &agent, project, memory, ClaimPhase::Execute).await;
    let memory_doc = create_doc(
        &s,
        &agent,
        project,
        DocumentOwner::Project(project),
        DocumentKind::Memory,
        "Project memory",
    )
    .await;
    let handoff = create_doc(
        &s,
        &agent,
        project,
        DocumentOwner::Task(memory),
        DocumentKind::Handoff,
        "H",
    )
    .await;
    report_success(
        &s,
        &agent,
        project,
        claim_id,
        &token,
        vec![handoff.latest_revision_id.as_uuid()],
        None,
    )
    .await;
    approve_work(&s, project, memory).await;

    let reloaded = s
        .store
        .get_task_context(&project, &memory, &agent)
        .await
        .unwrap();
    assert_eq!(reloaded.memory.len(), 1);
    assert_eq!(reloaded.memory[0].id, memory_doc.latest_revision_id);
    assert_eq!(epic_status(&s, epic).await, EpicStatus::Done);
    let task = s.store.get_task(&project, &memory).await.unwrap();
    assert_eq!(task.status, TaskStatus::Done);
}
