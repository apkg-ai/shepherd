mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use shepherd_server::logging::JsonLogger;

use common::world;

const ORIGIN: &str = "http://127.0.0.1:7437";
const DOCUMENT_TEXT: &str = "sentinel-document-text-4f1c";

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// The current-thread test runtime polls every request on this thread, so a
// thread-default subscriber sees them all.
#[tokio::test]
async fn request_logs_carry_the_outcome_and_never_a_credential_or_content() {
    let capture = Capture::default();
    let _guard =
        tracing::subscriber::set_default(JsonLogger::new(capture.clone(), tracing::Level::INFO));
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

    let text = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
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
