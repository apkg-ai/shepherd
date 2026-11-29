use std::sync::Arc;

use chrono::TimeDelta;
use shepherd_core::commands::CommandContext;
use shepherd_core::error::DomainError;
use shepherd_core::model::{
    Actor, ActorId, ActorKind, ClaimGrant, ClaimInput, ClaimPhase, Clock, CommandId, EpicCreate,
    GoalCreate, ProjectCreate, ProjectId, RenewInput, Task, TaskCreate, TestClock,
};
use shepherd_core::storage::rows::insert_actor;
use shepherd_core::storage::{Store, open, testing};
use uuid::Uuid;

struct Setup {
    dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Arc<Store>,
    owner: Actor,
    agent: Actor,
    project: ProjectId,
}

fn ctx(actor: &Actor, clock: &TestClock, expected_revision: Option<i64>) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision,
    }
}

async fn register(store: &Store, clock: &TestClock, kind: ActorKind, label: &str) -> Actor {
    let actor = Actor {
        id: ActorId::generate(clock.now()),
        kind,
        label: label.into(),
        revoked: false,
        created_at: clock.now(),
    };
    let inserted = actor.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &inserted).await }))
        .await
        .unwrap();
    actor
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
    let owner = register(&store, &clock, ActorKind::Human, "owner").await;
    let agent = register(&store, &clock, ActorKind::Agent, "agent").await;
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
    Setup {
        dir,
        clock,
        store: Arc::new(store),
        owner,
        agent,
        project,
    }
}

impl Setup {
    async fn task(&self) -> Task {
        let goal = self
            .store
            .create_goal(
                ctx(&self.owner, &self.clock, None),
                self.project,
                GoalCreate {
                    title: "G".into(),
                    description: None,
                },
            )
            .await
            .unwrap()
            .value;
        let epic = self
            .store
            .create_epic(
                ctx(&self.owner, &self.clock, None),
                self.project,
                goal.id,
                EpicCreate {
                    title: "E".into(),
                    description: None,
                },
            )
            .await
            .unwrap()
            .value;
        self.store
            .create_task(
                ctx(&self.owner, &self.clock, None),
                self.project,
                epic.id,
                TaskCreate {
                    title: "T".into(),
                    type_key: "code".into(),
                    planning_required: Some(false),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .value
    }

    async fn claim(&self, task: &Task, ttl_seconds: i64) -> ClaimGrant {
        self.store
            .claim_task(
                ctx(&self.agent, &self.clock, Some(task.revision.value())),
                self.project,
                task.id,
                ClaimInput {
                    phase: ClaimPhase::Execute,
                    submission_id: None,
                    ttl_seconds: Some(ttl_seconds),
                },
                &format!("claim-{}", task.id),
            )
            .await
            .unwrap()
            .into_inner()
    }

    async fn claim_status(&self, claim: &ClaimGrant) -> String {
        sqlx::query_scalar("SELECT status FROM claims WHERE id = ?1")
            .bind(claim.claim.id.to_string())
            .fetch_one(self.store.pool())
            .await
            .unwrap()
    }

    async fn events(&self) -> Vec<(String, String, String)> {
        sqlx::query_as("SELECT type, action, actor_id FROM events ORDER BY id")
            .fetch_all(self.store.pool())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn the_sweep_expires_lapsed_claims_once_as_the_system_actor() {
    let s = setup().await;
    let lapsing = s.claim(&s.task().await, 30).await;
    let live = s.claim(&s.task().await, 300).await;
    s.clock.advance(TimeDelta::seconds(31));
    let before = s.events().await.len();

    assert_eq!(s.store.sweep_expired_claims(100).await.unwrap(), 1);
    assert_eq!(s.claim_status(&lapsing).await, "expired");
    assert_eq!(s.claim_status(&live).await, "active");
    let events = s.events().await;
    assert_eq!(
        events[before..],
        [(
            "claim.changed".to_string(),
            "system.expire".to_string(),
            ActorId::SYSTEM.to_string()
        )]
    );

    // An idle second interval finds nothing and records nothing.
    assert_eq!(s.store.sweep_expired_claims(100).await.unwrap(), 0);
    assert_eq!(s.events().await.len(), events.len());
}

#[tokio::test]
async fn the_sweep_works_in_bounded_batches() {
    let s = setup().await;
    for _ in 0..3 {
        let task = s.task().await;
        s.claim(&task, 30).await;
    }
    s.clock.advance(TimeDelta::seconds(31));

    assert_eq!(s.store.sweep_expired_claims(2).await.unwrap(), 2);
    assert_eq!(s.store.sweep_expired_claims(2).await.unwrap(), 1);
    assert_eq!(s.store.sweep_expired_claims(2).await.unwrap(), 0);
}

#[tokio::test]
async fn a_command_judges_expiry_when_it_runs_not_when_it_was_sent() {
    let s = setup().await;
    let grant = s.claim(&s.task().await, 30).await;
    s.clock.advance(TimeDelta::seconds(10));
    // Built while the lease is still live, as the HTTP layer would.
    let renew_ctx = ctx(&s.agent, &s.clock, None);

    // A second writer holds the write lock while the lease runs out.
    let holder = open(testing::store_options(
        s.dir.path(),
        "shepherd.db",
        s.clock.clone(),
    ))
    .await
    .unwrap();
    let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let holding = tokio::spawn(async move {
        holder
            .command_transaction(move |_tx| {
                Box::pin(async move {
                    locked_tx.send(()).unwrap();
                    release_rx.await.ok();
                    Ok(())
                })
            })
            .await
            .unwrap();
    });
    locked_rx.await.unwrap();

    let store = s.store.clone();
    let claim_id = grant.claim.id;
    let project = s.project;
    let token = grant.lease_token.clone();
    let renewing = tokio::spawn(async move {
        store
            .renew_claim(
                renew_ctx,
                project,
                claim_id,
                &token,
                RenewInput {
                    ttl_seconds: Some(60),
                },
                "renew-hash",
            )
            .await
    });
    // Let the renew reach the lock and wait there before the lease lapses.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    s.clock.advance(TimeDelta::seconds(25));
    release_tx.send(()).unwrap();
    holding.await.unwrap();

    let renewed = renewing.await.unwrap();
    assert!(
        matches!(renewed, Err(DomainError::LeaseInvalid)),
        "a lease that lapsed while the command waited must not renew: {renewed:?}"
    );
}
