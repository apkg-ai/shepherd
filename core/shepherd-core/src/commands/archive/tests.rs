use std::sync::Arc;

use uuid::Uuid;

use super::*;
use crate::model::{
    Actor, ActorKind, Clock, DependencyCreate, EpicCreate, GoalCreate, ProjectCreate,
    ProjectSettings, TaskCreate, TestClock,
};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{store_options, test_clock};

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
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
        label: "owner".to_string(),
        revoked: false,
        created_at: clock.now(),
    };
    let registered = owner.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &registered).await }))
        .await
        .unwrap();
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
    }
}

struct Scope {
    project: ProjectId,
    goal: GoalId,
    epic: EpicId,
    task: TaskId,
}

async fn scope(f: &Fixture) -> Scope {
    let project = f
        .store
        .create_project(
            ctx(&f.owner, &f.clock, None),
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
    let goal = f
        .store
        .create_goal(
            ctx(&f.owner, &f.clock, None),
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
    let epic = f
        .store
        .create_epic(
            ctx(&f.owner, &f.clock, None),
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
    let task = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project,
            epic,
            TaskCreate {
                title: "T".to_string(),
                description: None,
                type_key: "code".to_string(),
                planning_required: None,
                plan_review: None,
                work_review: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    Scope {
        project,
        goal,
        epic,
        task,
    }
}

async fn seed_pending_submission(f: &Fixture, task: TaskId) -> String {
    crate::storage::testing::seed_submission(
        f.store.pool(),
        task,
        f.owner.id,
        "pending",
        &format_ts(&f.clock.now()),
    )
    .await
}

async fn complete_task(f: &Fixture, project: ProjectId, task: TaskId, revision: i64) {
    f.store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(revision)), project, task)
        .await
        .unwrap();
}

#[tokio::test]
async fn archive_task_needs_owner_terminal_state_and_quiet_work() {
    let f = fixture().await;
    let s = scope(&f).await;
    let agent = Actor {
        id: crate::model::ActorId::generate(f.clock.now()),
        kind: ActorKind::Agent,
        label: "agent".to_string(),
        revoked: false,
        created_at: f.clock.now(),
    };
    let registered = agent.clone();
    f.store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &registered).await }))
        .await
        .unwrap();

    let err = f
        .store
        .archive_task(
            ctx(&agent, &f.clock, Some(1)),
            s.project,
            s.task,
            "old".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));

    let err = f
        .store
        .archive_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task,
            "old".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));

    complete_task(&f, s.project, s.task, 1).await;
    let submission = seed_pending_submission(&f, s.task).await;
    let err = f
        .store
        .archive_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task,
            "old".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));

    sqlx::query("UPDATE submissions SET status = 'accepted' WHERE id = ?1")
        .bind(&submission)
        .execute(f.store.pool())
        .await
        .unwrap();
    let err = f
        .store
        .archive_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task,
            "  ".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "reason",
            ..
        }
    ));

    let archived = f
        .store
        .archive_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task,
            "old".into(),
        )
        .await
        .unwrap();
    assert!(archived.value.archived);
    assert_eq!(archived.value.archive.expect("record").reason, "old");
    assert_eq!(archived.value.revision.value(), 3);
    let reason: String = sqlx::query_scalar("SELECT reason FROM events WHERE id = ?1")
        .bind(archived.events[0])
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(reason, "old");

    // Archive is one-way and freezes the scope beneath it.
    let err = f
        .store
        .archive_task(
            ctx(&f.owner, &f.clock, Some(3)),
            s.project,
            s.task,
            "twice".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));
    let err = f
        .store
        .waive_task(
            ctx(&f.owner, &f.clock, Some(3)),
            s.project,
            s.task,
            "late".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));
}

#[tokio::test]
async fn archive_epic_requires_terminal_epic_and_no_descendant_work() {
    let f = fixture().await;
    let s = scope(&f).await;

    let err = f
        .store
        .archive_epic(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.epic,
            "done".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));

    complete_task(&f, s.project, s.task, 1).await;
    // The cascade completed the epic; a pending submission still blocks.
    let submission = seed_pending_submission(&f, s.task).await;
    let err = f
        .store
        .archive_epic(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.epic,
            "done".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));

    sqlx::query("UPDATE submissions SET status = 'accepted' WHERE id = ?1")
        .bind(&submission)
        .execute(f.store.pool())
        .await
        .unwrap();
    let archived = f
        .store
        .archive_epic(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.epic,
            "done".into(),
        )
        .await
        .unwrap();
    assert!(archived.value.archived);
    // Counts are unaffected by archive (plan/03).
    assert_eq!(archived.value.task_counts.total, 1);
    assert_eq!(archived.value.task_counts.done, 1);

    let err = f
        .store
        .block_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task,
            "beneath".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));
}

#[tokio::test]
async fn goal_and_project_archive_require_only_terminal_work() {
    let f = fixture().await;
    let s = scope(&f).await;

    let err = f
        .store
        .archive_goal(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.goal,
            "x".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
    let err = f
        .store
        .archive_project(ctx(&f.owner, &f.clock, Some(1)), s.project, "x".into())
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));

    f.store
        .cancel_epic(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.epic,
            "descoped".into(),
        )
        .await
        .unwrap();
    let archived_goal = f
        .store
        .archive_goal(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.goal,
            "wrapped".into(),
        )
        .await
        .unwrap();
    assert!(archived_goal.value.archived);

    let archived_project = f
        .store
        .archive_project(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            "wrapped".into(),
        )
        .await
        .unwrap();
    assert!(archived_project.value.archived);

    let err = f
        .store
        .archive_goal(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.goal,
            "twice".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));
}

#[tokio::test]
async fn goal_and_project_archive_reject_pending_work_in_scope() {
    let f = fixture().await;
    let s = scope(&f).await;
    f.store
        .cancel_epic(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.epic,
            "descoped".into(),
        )
        .await
        .unwrap();
    // Terminal work, but a pending submission is still unsettled: the
    // one-way archive must not freeze it (same rule as epic/task archive).
    let submission = seed_pending_submission(&f, s.task).await;
    let err = f
        .store
        .archive_goal(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.goal,
            "x".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));
    let err = f
        .store
        .archive_project(ctx(&f.owner, &f.clock, Some(1)), s.project, "x".into())
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));

    sqlx::query("UPDATE submissions SET status = 'accepted' WHERE id = ?1")
        .bind(&submission)
        .execute(f.store.pool())
        .await
        .unwrap();
    f.store
        .archive_goal(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.goal,
            "wrapped".into(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn archive_epic_rejects_a_live_task_under_a_terminal_epic() {
    let f = fixture().await;
    let s = scope(&f).await;
    f.store
        .cancel_epic(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.epic,
            "descoped".into(),
        )
        .await
        .unwrap();
    // Fixture-seeded inconsistency: revive the cancelled task directly.
    sqlx::query(
        "UPDATE tasks SET status = 'open', phase = 'execution', cancellation_actor_id = NULL, \
             cancellation_reason = NULL, cancellation_created_at = NULL WHERE id = ?1",
    )
    .bind(s.task.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let err = f
        .store
        .archive_epic(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.epic,
            "wrapped".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
}

#[tokio::test]
async fn archive_never_removes_dependency_edges() {
    let f = fixture().await;
    let s = scope(&f).await;
    let other = f
        .store
        .create_epic(
            ctx(&f.owner, &f.clock, None),
            s.project,
            s.goal,
            EpicCreate {
                title: "Other".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            s.project,
            DependencyCreate::Epic {
                dependent_id: other.id,
                prerequisite_id: s.epic,
            },
        )
        .await
        .unwrap();
    complete_task(&f, s.project, s.task, 1).await;
    f.store
        .archive_epic(
            ctx(&f.owner, &f.clock, Some(3)),
            s.project,
            s.epic,
            "done".into(),
        )
        .await
        .unwrap();
    let edges: i64 = sqlx::query_scalar("SELECT count(*) FROM epic_dependencies")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(edges, 1);
}
