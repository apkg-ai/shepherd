//! plan/13 recovery: a process killed inside a report restarts onto a valid
//! database that holds all of the report or none of it.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use shepherd_core::commands::{CommandContext, IdentityPaths};
use shepherd_core::model::{
    Actor, ActorId, ClaimInput, ClaimPhase, Clock, CommandId, EpicCreate, GoalCreate,
    ProjectCreate, ProjectId, ReportInput, ReviewPolicy, SessionOutcome, TaskCreate, TaskId,
    TestClock,
};
use shepherd_core::storage::{
    AesGcmCodec, DaemonLock, FileReplayKeyProvider, Store, StoreOptions, failpoint, maintenance,
    open, testing,
};
use uuid::Uuid;

const CHILD_DIR: &str = "SHEPHERD_CRASH_CHILD_DIR";
const CHILD_POINT: &str = "SHEPHERD_CRASH_CHILD_POINT";
const FIXTURE: &str = "crash-fixture.json";

struct Fixture {
    now: DateTime<Utc>,
    owner: ActorId,
    project: ProjectId,
    task: TaskId,
    claim: Uuid,
    lease: String,
    key: Uuid,
}

impl Fixture {
    fn save(&self, dir: &Path) {
        let value = json!({
            "now": self.now.to_rfc3339(), "owner": self.owner.to_string(),
            "project": self.project.to_string(), "task": self.task.to_string(),
            "claim": self.claim.to_string(), "lease": self.lease, "key": self.key.to_string(),
        });
        std::fs::write(dir.join(FIXTURE), value.to_string()).unwrap();
    }

    fn load(dir: &Path) -> Self {
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FIXTURE)).unwrap()).unwrap();
        let text = |field: &str| value[field].as_str().unwrap().to_string();
        Self {
            now: text("now").parse().unwrap(),
            owner: text("owner").parse().unwrap(),
            project: text("project").parse().unwrap(),
            task: text("task").parse().unwrap(),
            claim: text("claim").parse().unwrap(),
            lease: text("lease"),
            key: text("key").parse().unwrap(),
        }
    }
}

/// What the database held before the report began.
struct Before {
    task_revision: i64,
    events: i64,
}

// Production's codec and key file, so doctor can check the replies it sealed.
fn options(dir: &Path, clock: Arc<TestClock>) -> StoreOptions {
    let key = FileReplayKeyProvider::load(&IdentityPaths::new(dir).replay_key()).unwrap();
    StoreOptions {
        codec: Arc::new(AesGcmCodec::new(Arc::new(key))),
        ..testing::store_options(dir, "shepherd.db", clock)
    }
}

async fn open_at(dir: &Path, now: DateTime<Utc>) -> Store {
    open(options(dir, Arc::new(TestClock::new(now))))
        .await
        .expect("the database reopens and passes its startup checks")
}

fn ctx(owner: &Actor, now: DateTime<Utc>, key: Uuid, expected: Option<i64>) -> CommandContext {
    CommandContext {
        actor: owner.clone(),
        command_id: CommandId::generate(now),
        idempotency_key: key,
        request_hash: Some("crash-test".into()),
        expected_revision: expected,
    }
}

fn failed_report() -> ReportInput {
    ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "attempt failed".into(),
        failure_reason: "the process died".into(),
        pull_request_url: None,
        client: None,
        client_session_id: None,
        learnings: None,
        document_revision_ids: Vec::new(),
        links: json!([]),
    }
}

/// An owner holding an execute claim on one task, written to `dir`.
async fn seed(dir: &Path) -> (Fixture, Before) {
    let clock = testing::test_clock();
    let paths = IdentityPaths::new(dir);
    FileReplayKeyProvider::provision(&paths.replay_key()).unwrap();
    let store = open(options(dir, clock.clone())).await.unwrap();
    let owner = store.ensure_owner(&paths).await.unwrap().actor;
    let fresh = |clock: &TestClock| {
        clock.advance(TimeDelta::milliseconds(2));
        ctx(&owner, clock.now(), Uuid::now_v7(), None)
    };
    let project = store
        .create_project(
            fresh(&clock),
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
            fresh(&clock),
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
    let epic = store
        .create_epic(
            fresh(&clock),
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
    let task = store
        .create_task(
            fresh(&clock),
            project,
            epic,
            TaskCreate {
                title: "T".into(),
                type_key: "code".into(),
                planning_required: Some(false),
                plan_review: Some(ReviewPolicy::None),
                work_review: Some(ReviewPolicy::None),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    clock.advance(TimeDelta::milliseconds(2));
    let grant = store
        .claim_task(
            ctx(
                &owner,
                clock.now(),
                Uuid::now_v7(),
                Some(task.revision.value()),
            ),
            project,
            task.id,
            ClaimInput {
                phase: ClaimPhase::Execute,
                submission_id: None,
                ttl_seconds: None,
            },
            "claim-hash",
        )
        .await
        .unwrap()
        .into_inner();
    clock.advance(TimeDelta::milliseconds(2));
    let fixture = Fixture {
        now: clock.now(),
        owner: owner.id,
        project,
        task: task.id,
        claim: grant.claim.id,
        lease: grant.lease_token,
        key: Uuid::now_v7(),
    };
    let before = Before {
        task_revision: task_revision(&store, fixture.task).await,
        events: count(&store, "SELECT count(*) FROM events").await,
    };
    store.close().await;
    fixture.save(dir);
    (fixture, before)
}

/// Runs only as the child of a crash test: reports until the paused failpoint.
#[tokio::test]
async fn crash_child() {
    let (Some(dir), Some(point)) = (std::env::var_os(CHILD_DIR), std::env::var_os(CHILD_POINT))
    else {
        return;
    };
    let dir = Path::new(&dir);
    let point: u8 = point.to_str().unwrap().parse().unwrap();
    let _lock = DaemonLock::acquire(&dir.join("daemon.lock")).unwrap();
    let f = Fixture::load(dir);
    let store = open_at(dir, f.now).await;
    let owner = store.get_actor(&f.owner).await.unwrap().unwrap();
    store
        .failpoint
        .store(point | failpoint::PAUSE, Ordering::Relaxed);
    let outcome = store
        .report_claim(
            ctx(&owner, f.now, f.key, None),
            f.project,
            f.claim,
            &f.lease,
            failed_report(),
            "report-hash",
        )
        .await;
    panic!("the failpoint pauses forever, but the report returned {outcome:?}");
}

/// What a restart after the kill finds.
struct Restart {
    /// Deleted on drop: bind it for the whole test, never skip it with `..`.
    _dir: tempfile::TempDir,
    f: Fixture,
    before: Before,
    store: Store,
    /// Claims doctor sees past their lease a day later.
    expired: Vec<String>,
}

/// Seeds, runs the report in a child process, kills it with SIGKILL once it
/// pauses at `point`, runs doctor, and reopens the database.
async fn kill_at(point: u8) -> Restart {
    let dir = tempfile::tempdir().unwrap();
    let (fixture, before) = seed(dir.path()).await;
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child", "--nocapture", "--test-threads=1"])
        .env(CHILD_DIR, dir.path())
        .env(CHILD_POINT, point.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let (paused_tx, paused) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let marker = format!("{} {point}", failpoint::PAUSED);
        let reached = stdout
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains(&marker));
        let _ = paused_tx.send(reached);
    });
    let reached = paused
        .recv_timeout(Duration::from_secs(60))
        .unwrap_or(false);
    child.kill().unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        reached,
        "the child never paused at failpoint {point}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success(), "SIGKILL ends the child");

    // The kernel drops a dead process's advisory lock, so the next daemon starts.
    drop(DaemonLock::acquire(&dir.path().join("daemon.lock")).expect("the lock is free"));
    // Before the reopen checkpoints it: doctor must read the dead process's WAL.
    let report = maintenance::doctor(dir.path(), fixture.now + TimeDelta::days(1))
        .await
        .unwrap();
    assert!(report.passed(), "{:?}", report.issues);
    let expired = report
        .expired_claims
        .unwrap()
        .claims
        .into_iter()
        .map(|claim| claim.id)
        .collect();
    let store = open_at(dir.path(), fixture.now).await;
    Restart {
        _dir: dir,
        f: fixture,
        before,
        store,
        expired,
    }
}

async fn count(store: &Store, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn stored_replies(store: &Store, key: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM idempotency WHERE key = ?1")
        .bind(key.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn task_revision(store: &Store, task: TaskId) -> i64 {
    sqlx::query_scalar("SELECT revision FROM tasks WHERE id = ?1")
        .bind(task.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn claim_status(store: &Store, claim: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM claims WHERE id = ?1")
        .bind(claim.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap()
}

/// Whether the same-key retry replayed, and the session it answered with.
async fn retry(store: &Store, f: &Fixture) -> (bool, Uuid) {
    let owner = store.get_actor(&f.owner).await.unwrap().unwrap();
    let session = store
        .report_claim(
            ctx(&owner, f.now, f.key, None),
            f.project,
            f.claim,
            &f.lease,
            failed_report(),
            "report-hash",
        )
        .await
        .expect("the same-key retry succeeds");
    let replayed = session.is_replay();
    (replayed, session.into_inner().id)
}

async fn assert_nothing_landed(point: u8) {
    let Restart {
        _dir,
        f,
        before,
        store,
        expired,
    } = kill_at(point).await;
    assert_eq!(claim_status(&store, f.claim).await, "active");
    assert_eq!(expired, [f.claim.to_string()], "the sweeper will close it");
    assert_eq!(count(&store, "SELECT count(*) FROM sessions").await, 0);
    assert_eq!(stored_replies(&store, f.key).await, 0);
    assert_eq!(task_revision(&store, f.task).await, before.task_revision);
    assert_eq!(
        count(&store, "SELECT count(*) FROM events").await,
        before.events
    );

    let (replayed, _) = retry(&store, &f).await;
    assert!(!replayed, "nothing was stored to replay");
    assert_eq!(count(&store, "SELECT count(*) FROM sessions").await, 1);
    assert_eq!(claim_status(&store, f.claim).await, "reported");
    assert_eq!(
        task_revision(&store, f.task).await,
        before.task_revision + 1
    );
}

#[tokio::test]
async fn killed_after_lease_close_restarts_with_no_report() {
    assert_nothing_landed(failpoint::AFTER_LEASE_CLOSE).await;
}

#[tokio::test]
async fn killed_after_session_insert_restarts_with_no_report() {
    assert_nothing_landed(failpoint::AFTER_SESSION_INSERT).await;
}

#[tokio::test]
async fn killed_after_task_update_restarts_with_no_report() {
    assert_nothing_landed(failpoint::AFTER_TASK_UPDATE).await;
}

#[tokio::test]
async fn killed_after_event_insert_restarts_with_no_report() {
    assert_nothing_landed(failpoint::AFTER_EVENT_INSERT).await;
}

// The reply was lost with the process: the committed report replays.
#[tokio::test]
async fn killed_after_commit_restarts_with_the_whole_report() {
    let Restart {
        _dir,
        f,
        before,
        store,
        expired,
    } = kill_at(failpoint::AFTER_COMMIT).await;
    assert_eq!(claim_status(&store, f.claim).await, "reported");
    assert!(
        expired.is_empty(),
        "doctor reads the committed WAL: {expired:?}"
    );
    assert_eq!(stored_replies(&store, f.key).await, 1);
    assert_eq!(
        task_revision(&store, f.task).await,
        before.task_revision + 1
    );
    assert!(count(&store, "SELECT count(*) FROM events").await > before.events);
    let stored: String = sqlx::query_scalar("SELECT id FROM sessions")
        .fetch_one(store.pool())
        .await
        .unwrap();

    let (replayed, session) = retry(&store, &f).await;
    assert!(replayed);
    assert_eq!(session.to_string(), stored);
    assert_eq!(count(&store, "SELECT count(*) FROM sessions").await, 1);
}
