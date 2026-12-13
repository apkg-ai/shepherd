// plan/13: storage failures are survivable. A locked database answers a
// retryable 503, and a failing sweep is logged and retried, never fatal.

mod common;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use common::{Capture, World, capture_logs, seed_hierarchy, world};
use serde_json::json;
use shepherd_core::storage::failpoint;
use shepherd_server::shutdown::Shutdown;
use shepherd_server::sweeper::{SweepSchedule, spawn_claim_sweeper};

async fn count(w: &World, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(w.store.pool())
        .await
        .unwrap()
}

async fn stored_replies(w: &World, key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM idempotency WHERE key = ?1")
        .bind(key)
        .fetch_one(w.store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_locked_database_answers_storage_busy_and_the_same_key_retry_succeeds() {
    let (capture, _guard) = capture_logs();
    let w = world().await;
    let events = count(&w, "SELECT count(*) FROM events").await;
    // An independent writer holds the lock past the 5 s busy timeout.
    let options =
        sqlx::sqlite::SqliteConnectOptions::new().filename(w._dir.path().join("shepherd.db"));
    let mut outside = sqlx::ConnectOptions::connect(&options).await.unwrap();
    sqlx::raw_sql("BEGIN IMMEDIATE")
        .execute(&mut outside)
        .await
        .unwrap();

    let key = uuid::Uuid::now_v7().to_string();
    let create = || {
        w.owner(Method::POST, "/api/v1/projects")
            .header("idempotency-key", &key)
            .json(json!({ "name": "P" }))
    };
    let (status, headers, body) = create().send(&w.app).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "storage_busy");
    assert_eq!(body["detail"], "internal storage error");
    let request = headers["x-request-id"].to_str().unwrap();
    let line = capture
        .lines()
        .into_iter()
        .find(|line| line["request_id"] == request)
        .expect("the refused request is logged");
    assert_eq!(line["code"], "storage_busy", "{line}");
    assert!(
        line["cause"].as_str().unwrap().starts_with("sqlite 5:"),
        "{line}"
    );

    sqlx::raw_sql("ROLLBACK")
        .execute(&mut outside)
        .await
        .unwrap();
    sqlx::Connection::close(outside).await.unwrap();
    assert_eq!(count(&w, "SELECT count(*) FROM projects").await, 0);
    assert_eq!(count(&w, "SELECT count(*) FROM events").await, events);
    assert_eq!(stored_replies(&w, &key).await, 0);

    let (status, _, body) = create().send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(count(&w, "SELECT count(*) FROM projects").await, 1);
    assert_eq!(stored_replies(&w, &key).await, 1);
}

async fn wait_until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done().await {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn sweeper_lines(capture: &Capture, message: &str) -> Vec<serde_json::Value> {
    capture
        .lines()
        .into_iter()
        .filter(|line| line["message"] == message)
        .collect()
}

#[tokio::test]
async fn a_failing_sweep_is_logged_and_retried_until_it_succeeds() {
    let (capture, _guard) = capture_logs();
    let w = world().await;
    let h = seed_hierarchy(&w).await;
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
    let claim = grant["claim"]["id"].as_str().unwrap().to_string();
    let status_of = async || -> String {
        sqlx::query_scalar("SELECT status FROM claims WHERE id = ?1")
            .bind(&claim)
            .fetch_one(w.store.pool())
            .await
            .unwrap()
    };
    w.clock.advance(chrono::TimeDelta::hours(2));
    w.store.failpoint.store(failpoint::SWEEP, Ordering::Relaxed);

    let schedule = SweepSchedule {
        interval: Duration::from_millis(20),
        summary_every: Duration::from_millis(200),
    };
    let shutdown = Shutdown::default();
    let sweeper = spawn_claim_sweeper(w.store.clone(), shutdown.clone(), schedule);
    // A stalled tick can close a window after one repeat; wait for one that held several.
    let summary_of_repeats = || {
        sweeper_lines(&capture, "claim sweep still failing")
            .into_iter()
            .find(|line| line["failures"].as_u64().is_some_and(|n| n >= 2))
    };
    wait_until("a summary of repeated failures", async || {
        summary_of_repeats().is_some()
    })
    .await;
    assert!(
        !sweeper.is_finished(),
        "a failed sweep never stops the sweeper"
    );
    assert_eq!(status_of().await, "active");
    let failures = sweeper_lines(&capture, "claim sweep failed");
    assert_eq!(
        failures.len(),
        1,
        "repeats are summarized, not logged per sweep"
    );
    assert_eq!(failures[0]["level"], "WARN");
    assert_eq!(failures[0]["code"], "integrity_failure");
    assert_eq!(failures[0]["cause"], "corrupt stored value");
    let summary = summary_of_repeats().unwrap();
    assert_eq!(summary["level"], "WARN");
    assert_eq!(summary["code"], "integrity_failure");
    assert_eq!(summary["cause"], "corrupt stored value");
    let summarized = summary["failures"].as_u64().unwrap();

    w.store.failpoint.store(0, Ordering::Relaxed);
    wait_until("the recovery line", async || {
        !sweeper_lines(&capture, "claim sweep recovered").is_empty()
    })
    .await;
    assert_eq!(status_of().await, "expired");
    let recoveries = sweeper_lines(&capture, "claim sweep recovered");
    assert_eq!(recoveries.len(), 1);
    assert_eq!(recoveries[0]["level"], "INFO");
    assert!(
        recoveries[0]["failed_sweeps"].as_u64().unwrap() > summarized,
        "{}",
        recoveries[0]
    );
    shutdown.trigger();
    tokio::time::timeout(Duration::from_secs(5), sweeper)
        .await
        .expect("the sweeper stops on shutdown")
        .unwrap();
}
