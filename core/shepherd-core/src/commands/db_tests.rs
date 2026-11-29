use std::sync::Arc;

use uuid::Uuid;

use super::*;
use crate::model::{
    ActorId, ActorKind, Clock, EpicCreate, EpicId, GoalCreate, ProjectCreate, TaskCreate, TaskId,
    TestClock,
};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{store_options, test_clock};

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
    project: ProjectId,
    epic: EpicId,
    task_a: TaskId,
    task_b: TaskId,
}

fn ctx(actor: &Actor, clock: &TestClock) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: None,
    }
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
            ctx(&owner, &clock),
            ProjectCreate {
                name: "P".to_string(),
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
            ctx(&owner, &clock),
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
    let mut tasks = Vec::new();
    for title in ["A", "B"] {
        tasks.push(
            store
                .create_task(
                    ctx(&owner, &clock),
                    project,
                    epic,
                    TaskCreate {
                        title: title.to_string(),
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
        task_a: tasks[0],
        task_b: tasks[1],
    }
}

async fn seed_claim(f: &Fixture, task: TaskId, status: &str, expires_at: &str) -> String {
    crate::storage::testing::seed_claim(
        f.store.pool(),
        task,
        f.owner.id,
        "execute",
        status,
        &format_ts(&f.clock.now()),
        expires_at,
    )
    .await
}

async fn seed_submission(f: &Fixture, task: TaskId, status: &str) -> String {
    crate::storage::testing::seed_submission(
        f.store.pool(),
        task,
        f.owner.id,
        status,
        &format_ts(&f.clock.now()),
    )
    .await
}

async fn claim_row(f: &Fixture, id: &str) -> (String, Option<String>, String) {
    sqlx::query_as("SELECT status, closed_at, close_reason FROM claims WHERE id = ?1")
        .bind(id)
        .fetch_one(f.store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn revoke_active_claims_scopes_reconciles_expiry_and_skips_closed_rows() {
    let f = fixture().await;
    let now = format_ts(&f.clock.now());
    let future = "2027-01-01T00:00:00.000Z";
    let active_a = seed_claim(&f, f.task_a, "active", future).await;
    let released_a = seed_claim(&f, f.task_a, "released", future).await;
    let expired_b = seed_claim(&f, f.task_b, "active", "2020-01-01T00:00:00.000Z").await;

    let task_a = f.task_a;
    let stamp = now.clone();
    let closed = f
        .store
        .domain_transaction(move |tx, _now| {
            Box::pin(async move {
                revoke_active_claims(tx, ClaimScope::Task(task_a), &stamp, "blocked").await
            })
        })
        .await
        .unwrap();
    assert!(closed.expired.is_empty());
    assert_eq!(closed.revoked.len(), 1);
    assert_eq!(closed.revoked[0].id.to_string(), active_a);
    assert_eq!(closed.revoked[0].task_id, f.task_a);
    assert_eq!(closed.revoked[0].task_revision, 1);
    let (status, closed_at, close_reason) = claim_row(&f, &active_a).await;
    assert_eq!(
        (status.as_str(), close_reason.as_str()),
        ("revoked", "blocked")
    );
    assert_eq!(closed_at.as_deref(), Some(now.as_str()));
    assert_eq!(claim_row(&f, &released_a).await.0, "released");
    assert_eq!(claim_row(&f, &expired_b).await.0, "active");

    // Plan/05 step 4: an already-expired lease is reconciled, never
    // misattributed to the command reason.
    let epic = f.epic;
    let stamp = now.clone();
    let closed = f
        .store
        .domain_transaction(move |tx, _now| {
            Box::pin(async move {
                revoke_active_claims(tx, ClaimScope::Epic(epic), &stamp, "cancelled").await
            })
        })
        .await
        .unwrap();
    assert!(closed.revoked.is_empty());
    assert_eq!(closed.expired.len(), 1);
    assert_eq!(closed.expired[0].id.to_string(), expired_b);
    assert_eq!(closed.expired[0].task_id, f.task_b);
    let (status, closed_at, close_reason) = claim_row(&f, &expired_b).await;
    assert_eq!((status.as_str(), close_reason.as_str()), ("expired", ""));
    assert_eq!(closed_at.as_deref(), Some(now.as_str()));
}

#[tokio::test]
async fn withdraw_pending_submissions_bumps_and_skips_settled_rows() {
    let f = fixture().await;
    let now = format_ts(&f.clock.now());
    let pending_a = seed_submission(&f, f.task_a, "pending").await;
    let accepted_b = seed_submission(&f, f.task_b, "accepted").await;

    let epic = f.epic;
    let stamp = now.clone();
    let withdrawn = f
        .store
        .domain_transaction(move |tx, _now| {
            Box::pin(async move {
                withdraw_pending_submissions(tx, ClaimScope::Epic(epic), &stamp, "cancelled").await
            })
        })
        .await
        .unwrap();
    assert_eq!(withdrawn.len(), 1);
    assert_eq!(withdrawn[0].id.to_string(), pending_a);
    assert_eq!(withdrawn[0].revision, 2);
    assert_eq!(withdrawn[0].task_id, f.task_a);
    let (status, revision, reason): (String, i64, String) =
        sqlx::query_as("SELECT status, revision, withdraw_reason FROM submissions WHERE id = ?1")
            .bind(&pending_a)
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(
        (status.as_str(), revision, reason.as_str()),
        ("withdrawn", 2, "cancelled")
    );
    let untouched: String = sqlx::query_scalar("SELECT status FROM submissions WHERE id = ?1")
        .bind(&accepted_b)
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(untouched, "accepted");
}

#[tokio::test]
async fn commits_notify_subscribers_with_the_last_event_id() {
    let f = fixture().await;
    let mut rx = f.store.subscribe_events();

    // Plain domain transaction.
    f.store
        .create_goal(
            ctx(&f.owner, &f.clock),
            f.project,
            crate::model::GoalCreate {
                title: "G2".into(),
                description: None,
            },
        )
        .await
        .unwrap();
    let after_goal = rx.recv().await.unwrap();
    assert_eq!(
        after_goal,
        EventNotice {
            project_id: f.project,
            last_event_id: f.store.event_high_water().await.unwrap(),
        }
    );

    // Idempotent transaction path notifies too.
    crate::storage::testing::create_task_document(
        &f.store,
        &f.owner,
        f.project,
        f.task_a,
        crate::model::DocumentKind::Note,
    )
    .await;
    let after_document = rx.recv().await.unwrap();
    assert_eq!(
        after_document.last_event_id,
        f.store.event_high_water().await.unwrap()
    );
    assert!(after_document.last_event_id > after_goal.last_event_id);
}

#[tokio::test]
async fn only_commands_that_append_events_notify_and_only_their_project() {
    let f = fixture().await;
    let goal_ctx = ctx(&f.owner, &f.clock);
    let goal = || crate::model::GoalCreate {
        title: "G2".into(),
        description: None,
    };
    let mut rx = f.store.subscribe_events();
    f.store
        .create_goal(goal_ctx.clone(), f.project, goal())
        .await
        .unwrap();
    assert_eq!(rx.recv().await.unwrap().project_id, f.project);

    // A replay returns the sealed response and an idle sweep changes nothing.
    f.store
        .create_goal(goal_ctx, f.project, goal())
        .await
        .unwrap();
    f.store.sweep_expired_claims(100).await.unwrap();
    assert!(matches!(
        rx.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));

    let other = f
        .store
        .create_project(
            ctx(&f.owner, &f.clock),
            ProjectCreate {
                name: "Q".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    assert_eq!(
        rx.recv().await.unwrap(),
        EventNotice {
            project_id: other,
            last_event_id: f.store.event_high_water().await.unwrap(),
        }
    );
}

#[tokio::test]
async fn notifications_without_subscribers_do_not_fail_commits() {
    let f = fixture().await;
    // No subscriber exists; the commit must still succeed and persist.
    let goal = f
        .store
        .create_goal(
            ctx(&f.owner, &f.clock),
            f.project,
            crate::model::GoalCreate {
                title: "G2".into(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value;
    let mut rx = f.store.subscribe_events();
    assert!(
        rx.try_recv().is_err(),
        "no notification is buffered for a late subscriber"
    );
    let listed = f
        .store
        .list_goals(&f.project, &crate::queries::ListParams::default())
        .await
        .unwrap();
    assert!(listed.items.iter().any(|g| g.id == goal.id));
}

#[tokio::test]
async fn append_events_persists_the_command_reason() {
    let f = fixture().await;
    let command = ctx(&f.owner, &f.clock);
    let project = f.project;
    let epic_event = PendingEvent::claim(Uuid::nil(), 1, f.task_a);
    f.store
        .domain_transaction(move |tx, now| {
            Box::pin(async move {
                append_events(
                    tx,
                    &project,
                    &command.stamp(now),
                    "blockTask",
                    "why not",
                    vec![epic_event],
                )
                .await
            })
        })
        .await
        .unwrap();
    let (action, reason, event_type): (String, String, String) =
        sqlx::query_as("SELECT action, reason, type FROM events ORDER BY id DESC LIMIT 1")
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(
        (action.as_str(), reason.as_str(), event_type.as_str()),
        ("blockTask", "why not", "claim.changed")
    );
}
