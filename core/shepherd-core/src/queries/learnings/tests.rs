use chrono::TimeDelta;
use uuid::Uuid;

use super::*;
use crate::commands::CommandContext;
use crate::model::{
    Actor, ActorId, ActorKind, Clock, CommandId, EpicCreate, EpicId, GoalCreate, GoalId,
    ProjectCreate, TaskCreate, TestClock,
};
use crate::storage::open;
use crate::storage::rows::{format_ts, insert_actor};
use crate::storage::testing::{store_options, test_clock};

fn ctx(actor: &Actor, clock: &TestClock) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: None,
    }
}

fn params(limit: Option<u32>, cursor: Option<String>) -> ListParams {
    ListParams {
        limit,
        cursor,
        include_archived: false,
    }
}

fn test_uuid() -> String {
    Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string()
}

/// Direct-SQL session + work submission fixture carrying learnings.
async fn seed_learning(
    pool: &sqlx::SqlitePool,
    task: TaskId,
    producer: ActorId,
    status: &str,
    now: &str,
    learnings: &str,
) {
    let session = test_uuid();
    let id = test_uuid();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, started_at, ended_at, \
         outcome, summary, failure_reason, document_revision_ids, links, learnings) \
         VALUES (?1, ?2, ?5, ?3, 'execute', ?4, ?4, 'succeeded', '', '', '[]', '[]', ?6)",
    )
    .bind(&session)
    .bind(task.to_string())
    .bind(producer.to_string())
    .bind(now)
    .bind(test_uuid())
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
    .bind(now)
    .bind(task.to_string())
    .bind(producer.to_string())
    .bind(&session)
    .bind(status)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

struct Fixture {
    _dir: tempfile::TempDir,
    clock: std::sync::Arc<TestClock>,
    store: Store,
    owner: Actor,
    project: ProjectId,
    epic: EpicId,
    second_epic: EpicId,
    task_a: TaskId,
    task_b: TaskId,
    other_epic: EpicId,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = Actor {
        id: ActorId::generate(clock.now()),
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
            ctx(&owner, &clock),
            ProjectCreate {
                name: "P".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let other_project = store
        .create_project(
            ctx(&owner, &clock),
            ProjectCreate {
                name: "Q".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let goal = store
        .create_goal(
            ctx(&owner, &clock),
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
    let second_goal = store
        .create_goal(
            ctx(&owner, &clock),
            project,
            GoalCreate {
                title: "G2".into(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let other_goal = store
        .create_goal(
            ctx(&owner, &clock),
            other_project,
            GoalCreate {
                title: "G".into(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let make_epic = async |project: ProjectId, goal: GoalId| {
        store
            .create_epic(
                ctx(&owner, &clock),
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
            .id
    };
    let epic = make_epic(project, goal).await;
    let second_epic = make_epic(project, second_goal).await;
    let other_epic = make_epic(other_project, other_goal).await;
    let mut tasks = Vec::new();
    for title in ["A", "B"] {
        tasks.push(
            store
                .create_task(
                    ctx(&owner, &clock),
                    project,
                    epic,
                    TaskCreate {
                        title: title.into(),
                        type_key: "code".into(),
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .value
                .id,
        );
    }
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
        project,
        epic,
        second_epic,
        task_a: tasks[0],
        task_b: tasks[1],
        other_epic,
    }
}

#[tokio::test]
async fn epic_learnings_page_newest_first_with_scoped_cursor_and_404s() {
    let f = fixture().await;
    for (task, status, learnings) in [
        (f.task_a, "accepted", "first"),
        (f.task_a, "pending", "pending attempt"),
        (f.task_a, "accepted", "second"),
        (f.task_a, "rejected", "rejected attempt"),
        (f.task_b, "accepted", "third"),
    ] {
        seed_learning(
            f.store.pool(),
            task,
            f.owner.id,
            status,
            &format_ts(&f.clock.now()),
            learnings,
        )
        .await;
        f.clock.advance(TimeDelta::hours(1));
    }

    // Pages of one walk every accepted learning, newest first.
    let mut bodies = Vec::new();
    let mut cursor = None;
    loop {
        let page = f
            .store
            .list_epic_learnings(&f.project, &f.epic, &params(Some(1), cursor))
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        bodies.push(page.items[0].body.clone());
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(bodies, vec!["third", "second", "first"]);

    // The cursor is bound to its epic filter.
    let first = f
        .store
        .list_epic_learnings(&f.project, &f.epic, &params(Some(1), None))
        .await
        .unwrap();
    let cursor = first.next_cursor.clone().unwrap();
    assert!(matches!(
        f.store
            .list_epic_learnings(
                &f.project,
                &f.second_epic,
                &params(Some(1), Some(cursor.clone()))
            )
            .await,
        Err(DomainError::InvalidCursor(_))
    ));

    // Route membership is 404 before cursor validity.
    assert!(matches!(
        f.store
            .list_epic_learnings(&f.project, &f.other_epic, &params(Some(1), Some(cursor)))
            .await,
        Err(DomainError::NotFound)
    ));
    let unknown_epic = EpicId::generate(f.clock.now());
    assert!(matches!(
        f.store
            .list_epic_learnings(
                &f.project,
                &unknown_epic,
                &params(None, Some("bogus".into()))
            )
            .await,
        Err(DomainError::NotFound)
    ));
    let unknown_project = ProjectId::generate(f.clock.now());
    assert!(matches!(
        f.store
            .list_epic_learnings(&unknown_project, &f.epic, &params(None, None))
            .await,
        Err(DomainError::NotFound)
    ));

    // The memory setting gates the context only; the list still serves.
    sqlx::query(
        "UPDATE projects SET settings = json_set(settings, '$.memory', json('false')) \
         WHERE id = ?1",
    )
    .bind(f.project.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();
    let page = f
        .store
        .list_epic_learnings(&f.project, &f.epic, &params(None, None))
        .await
        .unwrap();
    assert_eq!(page.items.len(), 3);
}

#[tokio::test]
async fn epic_learnings_are_scoped_to_their_epic() {
    let f = fixture().await;
    let other_task = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock),
            f.project,
            f.second_epic,
            TaskCreate {
                title: "C".into(),
                type_key: "code".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    seed_learning(
        f.store.pool(),
        f.task_a,
        f.owner.id,
        "accepted",
        &format_ts(&f.clock.now()),
        "own epic notes",
    )
    .await;
    f.clock.advance(TimeDelta::hours(1));
    seed_learning(
        f.store.pool(),
        other_task,
        f.owner.id,
        "accepted",
        &format_ts(&f.clock.now()),
        "other epic notes",
    )
    .await;

    let own = f
        .store
        .list_epic_learnings(&f.project, &f.epic, &params(None, None))
        .await
        .unwrap();
    assert_eq!(own.items.len(), 1);
    assert_eq!(own.items[0].body, "own epic notes");
    assert_eq!(own.items[0].task_id, f.task_a);

    let other = f
        .store
        .list_epic_learnings(&f.project, &f.second_epic, &params(None, None))
        .await
        .unwrap();
    assert_eq!(other.items.len(), 1);
    assert_eq!(other.items[0].body, "other epic notes");
    assert_eq!(other.items[0].task_id, other_task);
}
