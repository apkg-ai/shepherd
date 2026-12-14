mod common;

use std::io::{ErrorKind, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use shepherd_server::logging::{JsonLogger, LogQueue};

use common::{Capture, capture_logs, world};

const ORIGIN: &str = "http://127.0.0.1:7437";
const DOCUMENT_TEXT: &str = "sentinel-document-text-4f1c";

#[tokio::test]
async fn request_logs_carry_the_outcome_and_never_a_credential_or_content() {
    let (capture, _guard) = capture_logs();
    let w = world().await;

    let (status, headers, body) = w
        .req(Method::POST, "/api/v1/session")
        .header("origin", ORIGIN)
        .json(json!({ "owner_token": w.owner_token }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let csrf = body["csrf_token"].as_str().unwrap().to_string();

    let (status, _, body) = w
        .req(Method::POST, "/api/v1/projects")
        .header("origin", ORIGIN)
        .header("cookie", &cookie)
        .header("X-CSRF-Token", &csrf)
        .idempotency()
        .json(json!({ "name": "P", "description": DOCUMENT_TEXT }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let project = body["id"].as_str().unwrap().to_string();
    let (status, _, _) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .json(json!({ "name": DOCUMENT_TEXT, "unknown": DOCUMENT_TEXT }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let text = capture.text();
    let lines = capture.lines();
    let operations: Vec<(&str, u64)> = lines
        .iter()
        .map(|line| {
            assert!(line["request_id"].as_str().is_some(), "{line}");
            assert!(line["duration_ms"].as_u64().is_some(), "{line}");
            assert_eq!(line["level"], "INFO");
            (
                line["operation"].as_str().unwrap(),
                line["status"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        operations,
        vec![
            ("POST /api/v1/session", 201),
            ("POST /api/v1/projects", 201),
            ("GET /api/v1/projects/{project_id}", 200),
            ("POST /api/v1/projects", 422),
        ]
    );
    let cookie_value = cookie.split_once('=').unwrap().1;
    for secret in [
        w.owner_token.trim(),
        cookie_value,
        &csrf,
        DOCUMENT_TEXT,
        &project,
    ] {
        assert!(!text.contains(secret), "{secret} leaked into {text}");
    }
}

const SUMMARY: &str = "sentinel-report-summary-9a7b";
const SETTING: &str = "sentinel-stored-setting-2c5d";

fn request_id(headers: &axum::http::HeaderMap) -> String {
    headers["x-request-id"].to_str().unwrap().to_string()
}

/// The single log line of the request whose response carried `id`.
fn line_for<'a>(lines: &'a [Value], id: &str) -> &'a Value {
    let matching: Vec<&Value> = lines.iter().filter(|l| l["request_id"] == id).collect();
    assert_eq!(matching.len(), 1, "one line per request id {id}");
    matching[0]
}

#[tokio::test]
async fn each_line_names_its_request_and_problem_but_never_a_lease_or_stored_value() {
    let (capture, _guard) = capture_logs();
    let w = world().await;
    let h = common::seed_hierarchy(&w).await;
    let agent = w.agent_token("sentinel-agent").await;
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
    let lease = grant["lease_token"].as_str().unwrap().to_string();
    let report = format!(
        "/api/v1/projects/{}/claims/{}/report",
        h.project,
        grant["claim"]["id"].as_str().unwrap()
    );
    let body = json!({
        "outcome": "failed",
        "summary": SUMMARY,
        "failure_reason": SUMMARY,
        "document_revision_ids": [],
        "links": [],
    });
    let (status, reported, _) = w
        .owner(Method::POST, &report)
        .idempotency()
        .header("x-lease-token", &lease)
        .json(body.clone())
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, spent, _) = w
        .owner(Method::POST, &report)
        .idempotency()
        .header("x-lease-token", &lease)
        .json(body)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // serde quotes a bad stored value in its error; the log must not.
    let settings = json!({
        "proposal_gate": true,
        "planning_required": false,
        "plan_review": SETTING,
        "work_review": "none",
    });
    sqlx::query("UPDATE projects SET settings = ?1 WHERE id = ?2")
        .bind(settings.to_string())
        .bind(&h.project)
        .execute(w.store.pool())
        .await
        .unwrap();
    let (status, corrupt, _) = w
        .owner(Method::GET, &format!("/api/v1/projects/{}", h.project))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    let (text, lines) = (capture.text(), capture.lines());
    for line in &lines {
        assert!(uuid::Uuid::parse_str(line["request_id"].as_str().unwrap()).is_ok());
    }
    let line = line_for(&lines, &request_id(&reported));
    assert_eq!(line["status"], 201);
    assert!(line.get("code").is_none(), "{line}");
    let line = line_for(&lines, &request_id(&spent));
    assert_eq!(line["code"], "lease_invalid", "{line}");
    let line = line_for(&lines, &request_id(&corrupt));
    assert_eq!(line["code"], "integrity_failure", "{line}");
    assert_eq!(line["cause"], "corrupt stored value", "{line}");
    for secret in [w.owner_token.trim(), &agent, &lease, SUMMARY, SETTING] {
        assert!(!text.contains(secret), "{secret} leaked into {text}");
    }
}

#[derive(Clone, Default)]
struct WriteCount(Arc<Mutex<Vec<usize>>>);

impl Write for WriteCount {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().push(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn each_event_reaches_the_stream_in_one_write() {
    let writes = WriteCount::default();
    let logger = JsonLogger::new(writes.clone(), tracing::Level::INFO);
    tracing::subscriber::with_default(logger, || {
        tracing::info!(
            request_id = "r",
            status = 200_u64,
            code = "x",
            "request completed"
        );
        tracing::warn!(code = "storage_busy", "claim sweep failed");
    });
    assert_eq!(writes.0.lock().unwrap().len(), 2);
}

/// Holds its first write until released, after saying it got there.
struct Stalled {
    entered: Option<Sender<()>>,
    release: Receiver<()>,
    out: Capture,
}

impl Write for Stalled {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Some(entered) = self.entered.take() {
            entered.send(()).unwrap();
            let _ = self.release.recv();
        }
        self.out.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_stalled_log_stream_drops_and_counts_lines_instead_of_blocking() {
    let (entered, reached) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let out = Capture::default();
    let stream = Stalled {
        entered: Some(entered),
        release: released,
        out: out.clone(),
    };
    let queue = LogQueue::spawn(stream, 2).unwrap();
    let logger = JsonLogger::new(queue.clone(), tracing::Level::INFO);
    let (logged, finished) = mpsc::channel();
    std::thread::spawn(move || {
        tracing::subscriber::with_default(logger, || {
            tracing::info!(n = 0_u64, "queued");
            reached.recv().unwrap();
            for n in 1..10_u64 {
                tracing::info!(n, "queued");
            }
        });
        logged.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(5))
        .expect("logging waited for the stalled stream");
    assert!(!queue.flush_within(Duration::from_millis(100)));

    release.send(()).unwrap();
    assert!(queue.flush_within(Duration::from_secs(5)));
    let written: Vec<(Value, Value)> = out
        .lines()
        .iter()
        .map(|line| (line["n"].clone(), line["dropped"].clone()))
        .collect();
    // Line 0 is held by the writer, 1 and 2 fill the queue, 3 to 9 are dropped.
    assert_eq!(
        written,
        [
            (json!(0), Value::Null),
            (Value::Null, json!(7)),
            (json!(1), Value::Null),
            (json!(2), Value::Null),
        ]
    );
    assert_eq!(out.lines()[1]["level"], "WARN");
}

/// A stream whose writes or flushes fail, as a closed stderr's do.
struct Failing {
    write: bool,
    flush: bool,
}

impl Write for Failing {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.write {
            return Err(ErrorKind::BrokenPipe.into());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.flush {
            return Err(ErrorKind::BrokenPipe.into());
        }
        Ok(())
    }
}

#[test]
fn a_flush_reports_whether_the_stream_took_every_line() {
    for (write, flush, written) in [
        (false, false, true),
        (true, false, false),
        (false, true, false),
    ] {
        let queue = LogQueue::spawn(Failing { write, flush }, 4).unwrap();
        let logger = JsonLogger::new(queue.clone(), tracing::Level::INFO);
        tracing::subscriber::with_default(logger, || tracing::info!("one line"));
        assert_eq!(
            queue.flush_within(Duration::from_secs(5)),
            written,
            "failing write {write}, failing flush {flush}"
        );
    }
}
