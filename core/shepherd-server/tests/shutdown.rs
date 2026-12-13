// plan/13 graceful stop: in-flight work finishes or rolls back, and nothing
// a client holds open can keep the daemon from releasing its lock.

mod common;
mod daemon;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use common::{World, seed_hierarchy, world, world_with};
use daemon::KillOnDrop;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shepherd_core::storage::{DaemonLock, Store, failpoint, open, testing};
use shepherd_server::shutdown::{self, Drain, Shutdown};
use shepherd_server::{AppState, AuthConfig};
use tower::ServiceExt;

const CHILD_DIR: &str = "SHEPHERD_SHUTDOWN_CHILD_DIR";
const FIXTURE: &str = "shutdown-fixture.json";

fn report_body() -> Value {
    json!({
        "outcome": "failed",
        "summary": "interrupted",
        "failure_reason": "the daemon stopped",
        "document_revision_ids": [],
        "links": [],
    })
}

/// Runs only as the child of the rollback test: serves with a short drain
/// while one report waits forever after its task update.
#[tokio::test(flavor = "multi_thread")]
async fn shutdown_child() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let dir = Path::new(&dir);
    let lock = DaemonLock::acquire(&dir.join("daemon.lock")).unwrap();
    let store = Arc::new(
        open(testing::store_options(
            dir,
            "shepherd.db",
            testing::test_clock(),
        ))
        .await
        .unwrap(),
    );
    store.failpoint.store(
        failpoint::AFTER_TASK_UPDATE | failpoint::PAUSE,
        Ordering::Relaxed,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Shutdown::default();
    shutdown::on_signals(&stop).unwrap();
    let app = shepherd_server::router(
        AppState::new(store.clone(), AuthConfig::new(addr.port(), false))
            .with_shutdown(stop.clone()),
        "does-not-exist",
    );
    let fixture: Value =
        serde_json::from_slice(&std::fs::read(dir.join(FIXTURE)).unwrap()).unwrap();
    std::thread::spawn(move || post_report(&addr.to_string(), &fixture));
    let drain = Drain {
        requests: Duration::from_millis(300),
        pool_close: Duration::from_millis(300),
    };
    shutdown::serve_until_stopped(listener, app, &stop, drain, Some(store), None, lock)
        .await
        .unwrap();
    assert!(
        DaemonLock::acquire(&dir.join("daemon.lock")).is_err(),
        "abandoned database work keeps the lock until the process exits"
    );
}

#[tokio::test]
async fn a_clean_stop_releases_the_lock_when_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let lock_path = dir.path().join("daemon.lock");
    let lock = DaemonLock::acquire(&lock_path).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stop = Shutdown::default();
    stop.trigger();
    shutdown::serve_until_stopped(
        listener,
        axum::Router::new(),
        &stop,
        Drain::DEFAULT,
        None,
        None,
        lock,
    )
    .await
    .unwrap();
    drop(DaemonLock::acquire(&lock_path).expect("a clean stop frees the lock"));
}

fn post_report(addr: &str, fixture: &Value) {
    let body = report_body().to_string();
    let field = |name: &str| fixture[name].as_str().unwrap().to_string();
    let mut stream = TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "POST {} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {}\r\n\
         Idempotency-Key: {}\r\nX-Lease-Token: {}\r\nContent-Type: application/json\r\n\
         Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        field("path"),
        field("token"),
        field("key"),
        field("lease"),
        body.len()
    )
    .unwrap();
    let _ = stream.read_to_string(&mut String::new());
}

struct Claimed {
    task_path: String,
    report_path: String,
    lease: String,
    revision: i64,
}

async fn claim_task(w: &World) -> Claimed {
    let h = seed_hierarchy(w).await;
    let task_path = format!("/api/v1/projects/{}/tasks/{}", h.project, h.task);
    let (_, _, task) = w.owner(Method::GET, &task_path).send(&w.app).await;
    let (status, _, grant) = w
        .owner(Method::POST, &format!("{task_path}/claims"))
        .idempotency()
        .if_match(task["revision"].as_i64().unwrap())
        .json(json!({ "phase": "execute" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
    let (_, _, task) = w.owner(Method::GET, &task_path).send(&w.app).await;
    Claimed {
        report_path: format!(
            "/api/v1/projects/{}/claims/{}/report",
            h.project,
            grant["claim"]["id"].as_str().unwrap()
        ),
        task_path,
        lease: grant["lease_token"].as_str().unwrap().to_string(),
        revision: task["revision"].as_i64().unwrap(),
    }
}

fn wait_for_line(child: &mut Child, marker: String) {
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let (found_tx, found) = std::sync::mpsc::channel();
    // Drains to the end, so the child's later output never hits a closed pipe.
    std::thread::spawn(move || {
        for line in stdout.lines().map_while(Result::ok) {
            if line.contains(&marker) {
                let _ = found_tx.send(true);
            }
        }
        let _ = found_tx.send(false);
    });
    assert!(
        found.recv_timeout(Duration::from_secs(60)).unwrap_or(false),
        "the child never paused"
    );
}

fn wait_for_exit(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the child did not exit within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

async fn reopen(dir: &Path) -> (Arc<Store>, axum::Router) {
    let store = Arc::new(
        open(testing::store_options(
            dir,
            "shepherd.db",
            testing::test_clock(),
        ))
        .await
        .expect("the database passes its startup checks"),
    );
    let app = shepherd_server::router(
        AppState::new(store.clone(), AuthConfig::new(7437, false)),
        "does-not-exist",
    );
    (store, app)
}

#[tokio::test]
async fn sigterm_rolls_back_a_command_stuck_past_the_drain() {
    let w = world().await;
    let claimed = claim_task(&w).await;
    let key = uuid::Uuid::now_v7().to_string();
    let dir = w._dir.path();
    let fixture = json!({
        "path": claimed.report_path,
        "token": w.owner_token.trim(),
        "lease": claimed.lease,
        "key": key,
    });
    std::fs::write(dir.join(FIXTURE), fixture.to_string()).unwrap();
    w.store.close().await;

    // Killed and reaped on any panic, so a failed test leaves no daemon behind.
    let mut child = KillOnDrop(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "shutdown_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_DIR, dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut stderr = child.0.stderr.take().unwrap();
    let stderr = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    wait_for_line(
        &mut child.0,
        format!("{} {}", failpoint::PAUSED, failpoint::AFTER_TASK_UPDATE),
    );
    let terminated = Command::new("kill")
        .args(["-TERM", &child.0.id().to_string()])
        .status()
        .unwrap();
    assert!(terminated.success());
    let status = wait_for_exit(&mut child.0, Duration::from_secs(5));
    assert!(status.success(), "{status:?}: {}", stderr.join().unwrap());

    drop(DaemonLock::acquire(&dir.join("daemon.lock")).expect("the stopped daemon freed its lock"));
    let (_store, app) = reopen(dir).await;
    let (_, _, task) = w.owner(Method::GET, &claimed.task_path).send(&app).await;
    assert_eq!(task["revision"], claimed.revision, "the report rolled back");
    let (_, _, sessions) = w
        .owner(Method::GET, &format!("{}/sessions", claimed.task_path))
        .send(&app)
        .await;
    assert_eq!(sessions["items"], json!([]), "{sessions}");

    let (status, _, session) = w
        .owner(Method::POST, &claimed.report_path)
        .header("idempotency-key", &key)
        .header("x-lease-token", &claimed.lease)
        .json(report_body())
        .send(&app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
}

/// Documents large enough that an unread export fills its channel and waits.
async fn seed_large_export(w: &World) -> String {
    let h = seed_hierarchy(w).await;
    let body = "x".repeat(60_000);
    for n in 0..8 {
        let (status, _, created) = w
            .owner(
                Method::POST,
                &format!("/api/v1/projects/{}/documents", h.project),
            )
            .idempotency()
            .json(json!({
                "owner_kind": "project",
                "owner_id": h.project,
                "kind": "note",
                "title": format!("Notes {n}"),
                "body": body,
                "links": [],
            }))
            .send(&w.app)
            .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
    }
    h.project
}

// busy=1 while any reader still holds a snapshot older than the last commit.
async fn checkpoint_busy(w: &World) -> i64 {
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(w._dir.path().join("shepherd.db"))
        .busy_timeout(Duration::from_millis(50));
    let mut conn = sqlx::ConnectOptions::connect(&options).await.unwrap();
    let (busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    sqlx::Connection::close(conn).await.unwrap();
    busy
}

/// Starts an export nobody reads, lets it fill its channel, then commits
/// once more so the export's snapshot is the oldest one.
async fn stalled_export(w: &World, project: &str) -> axum::response::Response {
    let request = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}/export"))
        .build();
    let response = w.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (status, _, _) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .json(json!({ "name": "after the snapshot" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED);
    response
}

async fn assert_snapshot_released(w: &World) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while checkpoint_busy(w).await != 0 {
        assert!(Instant::now() < deadline, "the export kept its snapshot");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn the_end_of_the_drain_aborts_an_unread_export_and_frees_its_snapshot() {
    let stop = Shutdown::default();
    let w = world_with({
        let stop = stop.clone();
        |state| state.with_shutdown(stop)
    })
    .await;
    let project = seed_large_export(&w).await;
    let response = stalled_export(&w, &project).await;
    assert_eq!(checkpoint_busy(&w).await, 1, "the export pins its snapshot");

    stop.trigger();
    stop.stop();
    assert_snapshot_released(&w).await;
    assert!(
        response.into_body().collect().await.is_err(),
        "a cut export must not look complete"
    );
}

#[tokio::test]
async fn a_stalled_export_is_abandoned_and_frees_its_snapshot() {
    let w = world_with(|state| state.with_stream_idle(Duration::from_millis(300))).await;
    let project = seed_large_export(&w).await;
    let response = stalled_export(&w, &project).await;
    assert_snapshot_released(&w).await;
    assert!(response.into_body().collect().await.is_err());
}
