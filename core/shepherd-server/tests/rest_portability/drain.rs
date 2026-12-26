use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::http::{Method, StatusCode};
use serde_json::json;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

use super::common::{TestRequest, World, world, world_with};
use super::{IMPORTS, seeded_export, staging_is_empty};

const IDLE: Duration = Duration::from_millis(600);
const CHUNK_BYTES: usize = 64 * 1024;
const BODY_BYTES: usize = 8 * 1024 * 1024;

/// Fixed 64 KiB chunks of `text` padded to `total`; the counter tracks bytes the server pulls.
fn counted_body(text: String, total: usize, counter: Arc<AtomicUsize>) -> Body {
    let mut bytes = text.into_bytes();
    assert!(bytes.len() <= total);
    bytes.resize(total, b' ');
    let chunks: Vec<Bytes> = bytes
        .chunks(CHUNK_BYTES)
        .map(Bytes::copy_from_slice)
        .collect();
    Body::from_stream(tokio_stream::iter(chunks).map(move |chunk| {
        counter.fetch_add(chunk.len(), Ordering::SeqCst);
        Ok::<Bytes, std::io::Error>(chunk)
    }))
}

async fn refused_after_reading(
    w: &World,
    request: TestRequest,
    text: String,
    status: StatusCode,
    code: &str,
) {
    let counter = Arc::new(AtomicUsize::new(0));
    let request = request.body(counted_body(text, BODY_BYTES, counter.clone()));
    let (actual, _, body) = request.send(&w.app).await;
    assert_eq!(actual, status, "{body}");
    assert_eq!(body["code"], code);
    assert_eq!(counter.load(Ordering::SeqCst), BODY_BYTES);
    assert!(staging_is_empty(w));
}

#[tokio::test]
async fn a_refusal_waits_for_the_rest_of_the_upload() {
    let w = world().await;

    // The gate refuses a missing Idempotency-Key.
    refused_after_reading(
        &w,
        w.owner(Method::POST, IMPORTS)
            .header("content-type", "application/json"),
        String::new(),
        StatusCode::PRECONDITION_REQUIRED,
        "precondition_required",
    )
    .await;

    // The handler refuses an agent before receiving.
    let agent = w.agent_token("importer").await;
    refused_after_reading(
        &w,
        w.req(Method::POST, IMPORTS)
            .bearer(&agent)
            .idempotency()
            .header("content-type", "application/json"),
        String::new(),
        StatusCode::FORBIDDEN,
        "forbidden",
    )
    .await;

    let (_, export) = seeded_export(&w).await;

    // The parser fails on the first byte.
    refused_after_reading(
        &w,
        w.owner(Method::POST, IMPORTS)
            .idempotency()
            .header("content-type", "application/json"),
        "x".to_string(),
        StatusCode::BAD_REQUEST,
        "malformed_request",
    )
    .await;

    // A record over the 2 MiB budget.
    let mut oversized = export.clone();
    oversized["goals"][0]["description"] = json!("x".repeat(3 * 1024 * 1024));
    refused_after_reading(
        &w,
        w.owner(Method::POST, IMPORTS)
            .idempotency()
            .header("content-type", "application/json"),
        oversized.to_string(),
        StatusCode::PAYLOAD_TOO_LARGE,
        "payload_too_large",
    )
    .await;

    // A staging rejection while the parser runs, with more records in flight than the channel holds.
    let w = world_with(|state| state.with_stream_idle(Duration::from_secs(2))).await;
    let (_, export) = seeded_export(&w).await;
    let goal = export["goals"][0].to_string();
    let mut text = String::from("{\"version\":\"9.9.9\",\"goals\":[");
    for index in 0..70 {
        if index > 0 {
            text.push(',');
        }
        text.push_str(&goal);
    }
    text.push(']');
    for (member, value) in export.as_object().unwrap() {
        if member == "version" || member == "goals" {
            continue;
        }
        text.push(',');
        text.push('"');
        text.push_str(member);
        text.push_str("\":");
        text.push_str(&value.to_string());
    }
    text.push('}');
    tokio::time::timeout(
        Duration::from_secs(30),
        refused_after_reading(
            &w,
            w.owner(Method::POST, IMPORTS)
                .idempotency()
                .header("content-type", "application/json"),
            text,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_import",
        ),
    )
    .await
    .expect("the refusal arrives well within 30 s");
}

#[tokio::test]
async fn an_endless_refused_upload_is_read_only_up_to_the_bound() {
    let w = world().await;
    let counter = Arc::new(AtomicUsize::new(0));
    let chunk = Bytes::from(vec![b' '; 1024 * 1024]);
    let chunks = std::iter::repeat_with(move || chunk.clone());
    let body = Body::from_stream(tokio_stream::iter(chunks).map({
        let counter = counter.clone();
        move |chunk| {
            counter.fetch_add(chunk.len(), Ordering::SeqCst);
            Ok::<Bytes, std::io::Error>(chunk)
        }
    }));
    let request = w
        .owner(Method::POST, IMPORTS)
        .header("content-type", "application/json")
        .body(body);
    let (status, _, body) = tokio::time::timeout(Duration::from_secs(60), request.send(&w.app))
        .await
        .expect("the drain is bounded");
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
    assert_eq!(body["code"], "precondition_required");
    let read = counter.load(Ordering::SeqCst);
    assert!(
        read >= 64 * 1024 * 1024,
        "reads up to the bound, got {read}"
    );
    assert!(
        read < 64 * 1024 * 1024 + 2 * 1024 * 1024,
        "stops at the bound, got {read}"
    );
}

#[tokio::test]
async fn a_refused_upload_that_expects_continue_is_not_read() {
    let w = world().await;
    let counter = Arc::new(AtomicUsize::new(0));
    let request = w
        .owner(Method::POST, IMPORTS)
        .header("content-type", "application/json")
        .header("expect", "100-continue")
        .body(counted_body(
            String::new(),
            4 * 1024 * 1024,
            counter.clone(),
        ));
    let (status, _, body) = request.send(&w.app).await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
    assert_eq!(body["code"], "precondition_required");
    assert_eq!(counter.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_silent_refused_upload_is_answered_within_the_idle_limit() {
    let w = world_with(|state| state.with_stream_idle(IDLE)).await;
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    let request = w
        .owner(Method::POST, IMPORTS)
        .header("content-type", "application/json")
        .body(Body::from_stream(ReceiverStream::new(rx)));
    let started = Instant::now();
    let (status, _, body) = request.send(&w.app).await;
    let elapsed = started.elapsed();
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
    assert_eq!(body["code"], "precondition_required");
    assert!(elapsed >= IDLE, "waits out the silent body: {elapsed:?}");
    assert!(elapsed < 5 * IDLE, "answers within the bound: {elapsed:?}");
    drop(tx);
}

/// Sends `first`, then 8 chunks 200 ms apart: 1.6 s in all, past the 1 s idle limit.
async fn refused_after_a_steady_upload(
    w: &World,
    request: TestRequest,
    first: &'static [u8],
    status: StatusCode,
    code: &str,
) {
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    let counter = Arc::new(AtomicUsize::new(0));
    let body = Body::from_stream(ReceiverStream::new(rx).map({
        let counter = counter.clone();
        move |chunk| {
            if let Ok(bytes) = &chunk {
                counter.fetch_add(bytes.len(), Ordering::SeqCst);
            }
            chunk
        }
    }));
    let sender = tokio::spawn(async move {
        tx.send(Ok(Bytes::from_static(first))).await.unwrap();
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            tx.send(Ok(Bytes::from(vec![b' '; CHUNK_BYTES])))
                .await
                .unwrap();
        }
    });
    let (actual, _, body) = request.body(body).send(&w.app).await;
    assert_eq!(actual, status, "{body}");
    assert_eq!(body["code"], code);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        first.len() + 8 * CHUNK_BYTES
    );
    sender.await.unwrap();
}

#[tokio::test]
async fn a_steady_refused_upload_is_read_past_the_idle_limit() {
    let w = world_with(|state| state.with_stream_idle(Duration::from_secs(1))).await;
    refused_after_a_steady_upload(
        &w,
        w.owner(Method::POST, IMPORTS)
            .header("content-type", "application/json"),
        b" ",
        StatusCode::PRECONDITION_REQUIRED,
        "precondition_required",
    )
    .await;
    refused_after_a_steady_upload(
        &w,
        w.owner(Method::POST, IMPORTS)
            .idempotency()
            .header("content-type", "application/json"),
        b"x",
        StatusCode::BAD_REQUEST,
        "malformed_request",
    )
    .await;
}
