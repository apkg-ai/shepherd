use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::http::{Method, StatusCode};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tower::ServiceExt;

use super::common::{TestRequest, World, world, world_with};
use super::{IMPORTS, project_count, seeded_export, staging_is_empty};

const IDLE: Duration = Duration::from_millis(600);

type Sender = mpsc::Sender<Result<Bytes, std::io::Error>>;

/// An import whose body is whatever the returned sender pushes, when it does.
fn streamed(w: &World) -> (Sender, TestRequest) {
    let (tx, rx) = mpsc::channel(16);
    let request = w
        .owner(Method::POST, IMPORTS)
        .idempotency()
        .header("content-type", "application/json")
        .body(Body::from_stream(ReceiverStream::new(rx)));
    (tx, request)
}

fn halves(text: &str) -> (Bytes, Bytes) {
    let (head, tail) = text.split_at(text.len() / 2);
    (Bytes::from(head.to_string()), Bytes::from(tail.to_string()))
}

#[tokio::test]
async fn a_stalled_upload_times_out_and_imports_nothing() {
    let w = world_with(|state| state.with_stream_idle(IDLE)).await;
    let (_, export) = seeded_export(&w).await;
    let before = project_count(&w).await;
    let (head, _) = halves(&export.to_string());
    let (tx, request) = streamed(&w);
    tx.send(Ok(head)).await.unwrap();

    let started = Instant::now();
    let (status, _, body) = request.send(&w.app).await;
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT, "{body}");
    assert_eq!(body["code"], "import_timeout");
    assert!(started.elapsed() >= IDLE);
    drop(tx);
    assert_eq!(project_count(&w).await, before);
    assert!(staging_is_empty(&w));
}

#[tokio::test]
async fn a_slow_but_steady_upload_succeeds() {
    let w = world_with(|state| state.with_stream_idle(IDLE)).await;
    let (_, export) = seeded_export(&w).await;
    let text = export.to_string();
    let (tx, request) = streamed(&w);
    let parts: Vec<Bytes> = text
        .as_bytes()
        .chunks(text.len().div_ceil(5))
        .map(Bytes::copy_from_slice)
        .collect();
    let started = Instant::now();
    tokio::spawn(async move {
        for part in parts {
            tokio::time::sleep(IDLE / 3).await;
            tx.send(Ok(part)).await.unwrap();
        }
    });

    let (status, _, body) = request.send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        started.elapsed() > IDLE,
        "the whole upload outlasts the idle limit"
    );
}

#[tokio::test]
async fn a_broken_upload_imports_nothing() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let before = project_count(&w).await;
    let (head, _) = halves(&export.to_string());
    let (tx, request) = streamed(&w);
    tx.send(Ok(head)).await.unwrap();
    tx.send(Err(std::io::Error::other("connection reset")))
        .await
        .unwrap();

    let (status, _, body) = request.send(&w.app).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "malformed_request");
    assert_eq!(project_count(&w).await, before);
    assert!(staging_is_empty(&w));
}

#[tokio::test]
async fn a_disconnect_mid_upload_leaves_no_staging_file() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let (head, _) = halves(&export.to_string());
    let (tx, request) = streamed(&w);
    tx.send(Ok(head)).await.unwrap();
    let upload = tokio::spawn(w.app.clone().oneshot(request.build()));

    let deadline = Instant::now() + Duration::from_secs(5);
    while staging_is_empty(&w) {
        assert!(
            Instant::now() < deadline,
            "the import never started staging"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    upload.abort();
    assert!(upload.await.unwrap_err().is_cancelled());
    assert!(staging_is_empty(&w));
    drop(tx);
}
