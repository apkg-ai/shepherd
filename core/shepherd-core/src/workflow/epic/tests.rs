use std::collections::HashSet;

use super::*;
use crate::commands::CommandContext;
use crate::model::{Actor, ActorKind, Clock, EpicCreate, GoalCreate, ProjectCreate, TestClock};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{store_options, test_clock};
use uuid::Uuid;

fn ctx(actor: &Actor, clock: &TestClock) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: crate::model::CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: None,
    }
}

fn counts(total: i64, done: i64, cancelled: i64, waived: i64) -> Counts {
    Counts {
        total,
        done,
        cancelled,
        waived,
    }
}

#[test]
fn auto_completion_needs_every_nonwaived_task_done() {
    assert!(auto_completable(counts(3, 3, 0, 0)));
    assert!(auto_completable(counts(3, 2, 1, 1)));
    assert!(!auto_completable(counts(3, 2, 0, 0)));
    // A cancelled task without a waiver keeps blocking completion.
    assert!(!auto_completable(counts(3, 2, 1, 0)));
    // Empty and all-waived epics are the owner's explicit call.
    assert!(!auto_completable(counts(0, 0, 0, 0)));
    assert!(!auto_completable(counts(2, 0, 2, 2)));
}

#[test]
fn explicit_completion_covers_empty_and_all_waived_only() {
    assert!(explicitly_completable(counts(0, 0, 0, 0)));
    assert!(explicitly_completable(counts(2, 0, 2, 2)));
    assert!(!explicitly_completable(counts(3, 3, 0, 0)));
    assert!(!explicitly_completable(counts(3, 2, 1, 1)));
}

// 501 revoked-claim tasks = one full chunk plus the boundary remainder.
#[tokio::test]
async fn bump_tasks_crosses_the_chunk_boundary_without_lost_or_double_bumps() {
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
    let seeded = owner.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &seeded).await }))
        .await
        .unwrap();
    let project = store
        .create_project(
            ctx(&owner, &clock),
            ProjectCreate {
                name: "P".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    let goal = store
        .create_goal(
            ctx(&owner, &clock),
            project.id,
            GoalCreate {
                title: "G".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value;
    let epic = store
        .create_epic(
            ctx(&owner, &clock),
            project.id,
            goal.id,
            EpicCreate {
                title: "E".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value;

    let ids: Vec<TaskId> = (0..501).map(|_| TaskId::generate(clock.now())).collect();
    let now = format_ts(&clock.now());
    let mut tx = store.pool().begin().await.unwrap();
    for (i, id) in ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, \
                 epic_id, title, description, type_key, status, phase, planning_required, \
                 plan_review, work_review, archived, attempt_count) \
                 VALUES (?1, 1, ?2, ?2, ?3, ?4, ?5, '', 'code', 'open', 'execution', 0, \
                 'none', 'none', 0, 0)",
        )
        .bind(id.to_string())
        .bind(&now)
        .bind(project.id.to_string())
        .bind(epic.id.to_string())
        .bind(format!("task-{i}"))
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let mut conn = store.pool().acquire().await.unwrap();
    let bumped = bump_tasks(&mut conn, &ids, &now).await.unwrap();

    assert_eq!(bumped.len(), 501);
    assert_eq!(
        bumped.iter().map(|(id, _)| *id).collect::<HashSet<_>>(),
        ids.iter().copied().collect::<HashSet<_>>()
    );
    assert!(bumped.iter().all(|(_, revision)| revision.value() == 2));
}
