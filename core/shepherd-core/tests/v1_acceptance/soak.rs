// Ten agents on ten independent pools work fifty agent-reviewed tasks while
// some leases are abandoned and the clock runs past them (A08, A09).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::TimeDelta;
use shepherd_core::error::DomainError;
use shepherd_core::model::{
    Actor, ActorKind, ClaimInput, ClaimPhase, Clock, DocumentCreate, DocumentKind, DocumentOwner,
    EpicCreate, GoalCreate, ProjectCreate, ProjectId, ProjectSettings, ReportInput, ReviewDecision,
    ReviewInput, ReviewPolicy, SessionOutcome, TaskCreate, TaskId, TestClock,
};
use shepherd_core::queries::{ListParams, WorkFilters, WorkPhase};
use shepherd_core::storage::{Store, testing};
use uuid::Uuid;

use crate::fixtures::{ctx, open_store, register};
use crate::invariants::{History, violations};
use crate::model::Rng;

const TASKS: usize = 50;
const AGENTS: usize = 10;

/// A lost race or an expired lease; anything else fails the soak.
fn lost(err: &DomainError) -> bool {
    matches!(
        err,
        DomainError::RevisionConflict { .. }
            | DomainError::NotEligible(_)
            | DomainError::TerminalScope
            | DomainError::LeaseInvalid
            | DomainError::ActiveWork(_)
            | DomainError::SubmissionSuperseded(_)
    )
}

fn settle<T>(result: Result<T, DomainError>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(err) if lost(&err) => None,
        Err(err) => panic!("unexpected refusal: {err:?}"),
    }
}

async fn task_revision(store: &Store, task: TaskId) -> i64 {
    sqlx::query_scalar("SELECT revision FROM tasks WHERE id = ?1")
        .bind(task.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap()
}

struct Agent {
    actor: Actor,
    store: Store,
    clock: Arc<TestClock>,
    project: ProjectId,
    rng: Rng,
}

impl Agent {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        self.clock.now()
    }

    /// Reviews another agent's pending submission; true when it found one to try.
    async fn review_one(&mut self) -> bool {
        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id, task_id, revision FROM submissions \
             WHERE status = 'pending' AND producer_id != ?1",
        )
        .bind(self.actor.id.to_string())
        .fetch_all(self.store.pool())
        .await
        .unwrap();
        let Some((submission, task, revision)) = self.rng.pick(&rows) else {
            return false;
        };
        let (submission, task): (Uuid, TaskId) =
            (submission.parse().unwrap(), task.parse().unwrap());
        let current = task_revision(&self.store, task).await;
        let input = ClaimInput {
            phase: ClaimPhase::Review,
            submission_id: Some(submission),
            ttl_seconds: None,
        };
        let claim = self.store.claim_task(
            ctx(&self.actor, self.now(), Some(current)),
            self.project,
            task,
            input,
            "review-claim",
        );
        let Some(grant) = settle(claim.await) else {
            return true;
        };
        let grant = grant.into_inner();
        let input = ReviewInput {
            decision: ReviewDecision::Approve,
            reason: "checked".into(),
            claim_id: Some(grant.claim.id),
        };
        let review = self.store.review_submission(
            ctx(&self.actor, self.now(), Some(revision)),
            self.project,
            submission,
            Some(&grant.lease_token),
            input,
            "review",
        );
        settle(review.await);
        true
    }

    /// Claims eligible work and reports it, or abandons the lease one time in eight.
    async fn execute_one(&mut self) -> bool {
        let params = ListParams::default();
        let work = self
            .store
            .list_work(
                &self.actor,
                &self.project,
                WorkPhase::Execute,
                &WorkFilters::default(),
                &params,
            )
            .await
            .unwrap();
        let Some(view) = self.rng.pick(&work.items) else {
            return false;
        };
        let task = view.task.id;
        let input = ClaimInput {
            phase: ClaimPhase::Execute,
            submission_id: None,
            ttl_seconds: None,
        };
        let claim = self.store.claim_task(
            ctx(&self.actor, self.now(), Some(view.task.revision.value())),
            self.project,
            task,
            input,
            "claim",
        );
        let Some(grant) = settle(claim.await) else {
            return true;
        };
        if self.rng.chance(12) {
            return true;
        }
        let grant = grant.into_inner();
        let document = DocumentCreate {
            owner: DocumentOwner::Task(task),
            kind: DocumentKind::Finding,
            title: "Findings".into(),
            body: "done".into(),
            links: Vec::new(),
        };
        let created = self.store.create_document(
            ctx(&self.actor, self.now(), None),
            self.project,
            document,
            "finding",
        );
        let Some(document) = settle(created.await) else {
            return true;
        };
        let input = ReportInput {
            outcome: SessionOutcome::Succeeded,
            summary: "done".into(),
            failure_reason: String::new(),
            pull_request_url: None,
            client: None,
            client_session_id: None,
            learnings: None,
            document_revision_ids: vec![document.into_inner().latest_revision_id.as_uuid()],
            links: serde_json::json!([]),
        };
        let report = self.store.report_claim(
            ctx(&self.actor, self.now(), None),
            self.project,
            grant.claim.id,
            &grant.lease_token,
            input,
            "report",
        );
        settle(report.await);
        true
    }
}

async fn done_count(store: &Store) -> usize {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE status = 'done'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    count as usize
}

async fn board(store: &Store, owner: &Actor, clock: &TestClock) -> ProjectId {
    let settings = ProjectSettings {
        proposal_gate: true,
        planning_required: false,
        plan_review: ReviewPolicy::Agent,
        work_review: ReviewPolicy::Agent,
        memory: false,
    };
    let input = ProjectCreate {
        name: "Soak".into(),
        settings: Some(settings),
        ..Default::default()
    };
    let project = store
        .create_project(ctx(owner, clock.now(), None), input)
        .await
        .unwrap();
    let project = project.value.id;
    let goal = GoalCreate {
        title: "G".into(),
        description: None,
    };
    let goal = store
        .create_goal(ctx(owner, clock.now(), None), project, goal)
        .await
        .unwrap();
    let epic = EpicCreate {
        title: "E".into(),
        description: None,
    };
    let epic = store.create_epic(ctx(owner, clock.now(), None), project, goal.value.id, epic);
    let epic = epic.await.unwrap().value.id;
    for i in 0..TASKS {
        let input = TaskCreate {
            title: format!("T{i}"),
            type_key: "code".into(),
            ..Default::default()
        };
        store
            .create_task(ctx(owner, clock.now(), None), project, epic, input)
            .await
            .unwrap();
    }
    project
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ten_agents_on_independent_pools_finish_every_task_once_through_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    let store = open_store(&dir, clock.clone()).await;
    let owner = register(&store, clock.now(), ActorKind::Human, "owner").await;
    let project = board(&store, &owner, &clock).await;

    let mut actors = Vec::new();
    let mut handles = Vec::new();
    let finished = Arc::new(AtomicBool::new(false));
    for i in 0..AGENTS {
        let actor = register(&store, clock.now(), ActorKind::Agent, &format!("agent-{i}")).await;
        actors.push(actor.clone());
        let mut agent = Agent {
            actor,
            store: open_store(&dir, clock.clone()).await,
            clock: clock.clone(),
            project,
            rng: Rng::new(0x50A4_0000 + i as u64),
        };
        let finished = finished.clone();
        handles.push(tokio::spawn(async move {
            while !finished.load(Ordering::SeqCst) {
                let busy = agent.review_one().await || agent.execute_one().await;
                if !busy {
                    tokio::task::yield_now().await;
                }
            }
        }));
    }

    // The clock moves a minute at a time, so abandoned leases expire after five ticks.
    let mut ticks = 0;
    while done_count(&store).await < TASKS {
        ticks += 1;
        assert!(ticks < 2_000, "the agents stalled");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        clock.advance(TimeDelta::seconds(60));
    }
    finished.store(true, Ordering::SeqCst);
    for handle in handles {
        handle.await.unwrap();
    }

    let mut all = vec![owner];
    all.extend(actors);
    let found = violations(&store, project, &all, &mut History::default()).await;
    assert!(found.is_empty(), "{found:#?}");
    let checks: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT t.attempt_count, \
           (SELECT COUNT(*) FROM sessions s WHERE s.task_id = t.id), \
           (SELECT COUNT(*) FROM submissions s WHERE s.task_id = t.id AND s.status = 'accepted'), \
           (SELECT COUNT(*) FROM reviews r JOIN submissions s ON s.id = r.submission_id \
            WHERE s.task_id = t.id) \
         FROM tasks t",
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert_eq!(
        checks,
        vec![(1, 1, 1, 1); TASKS],
        "one attempt, session, acceptance, review each"
    );
    let expired: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM claims WHERE status = 'expired'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert!(
        expired > 0,
        "some abandoned lease expired and its task was finished by another"
    );
}
