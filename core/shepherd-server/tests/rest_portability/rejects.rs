use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::common::{TestRequest, World, world};
use super::{IMPORTS, exported_with_session, project_count, seeded_export, staging_is_empty};

/// Sends a rejected import and proves it left nothing behind.
async fn rejected(
    w: &World,
    request: TestRequest,
    status: StatusCode,
    code: &str,
    pointer: Option<&str>,
    label: &str,
) {
    let before = project_count(w).await;
    let (actual, _, body) = request.send(&w.app).await;
    assert_eq!(actual, status, "{label}: {body}");
    assert_eq!(body["code"], code, "{label}: {body}");
    if let Some(pointer) = pointer {
        assert_eq!(body["errors"][0]["field"], pointer, "{label}: {body}");
    }
    assert_eq!(project_count(w).await, before, "{label}");
    assert!(staging_is_empty(w), "{label}");
}

fn raw(w: &World, text: String) -> TestRequest {
    w.owner(Method::POST, IMPORTS)
        .idempotency()
        .header("content-type", "application/json")
        .body_text(&text)
}

fn edited(export: &Value, edit: impl FnOnce(&mut Value)) -> String {
    let mut copy = export.clone();
    edit(&mut copy);
    copy.to_string()
}

#[tokio::test]
async fn header_problems_are_refused_before_any_upload() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let body = export.to_string();
    let base = || w.owner(Method::POST, IMPORTS);
    let cases = [
        (
            "missing key",
            base().header("content-type", "application/json"),
            StatusCode::PRECONDITION_REQUIRED,
            "precondition_required",
        ),
        (
            "malformed key",
            base()
                .header("idempotency-key", "not-a-uuid")
                .header("content-type", "application/json"),
            StatusCode::BAD_REQUEST,
            "malformed_request",
        ),
        (
            "not json",
            base().idempotency().header("content-type", "text/plain"),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
    ];
    for (label, request, status, code) in cases {
        let request = request.body_text(&body);
        rejected(&w, request, status, code, None, label).await;
    }
}

#[tokio::test]
async fn malformed_and_invalid_documents_import_nothing() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let text = export.to_string();
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let cases: Vec<(&str, String, StatusCode, &str, Option<&str>)> = vec![
        (
            "truncated",
            text[..text.len() / 2].to_string(),
            StatusCode::BAD_REQUEST,
            "malformed_request",
            None,
        ),
        (
            "trailing bytes",
            format!("{text} x"),
            StatusCode::BAD_REQUEST,
            "malformed_request",
            None,
        ),
        (
            "not an object",
            "[]".into(),
            invalid,
            "invalid_import",
            Some(""),
        ),
        (
            "section not an array",
            r#"{"goals": {}}"#.into(),
            invalid,
            "invalid_import",
            Some("/goals"),
        ),
        (
            "unknown member",
            r#"{"extra": 1}"#.into(),
            invalid,
            "invalid_import",
            Some(""),
        ),
        (
            "repeated member",
            r#"{"exported_at": "2026-09-14T09:00:00Z", "exported_at": "2026-09-14T09:00:00Z"}"#
                .into(),
            invalid,
            "invalid_import",
            Some("/exported_at"),
        ),
        (
            "missing exported_at",
            edited(&export, |doc| {
                doc.as_object_mut().unwrap().remove("exported_at");
            }),
            invalid,
            "invalid_import",
            Some("/exported_at"),
        ),
        (
            "missing section",
            edited(&export, |doc| {
                doc.as_object_mut().unwrap().remove("reviews");
            }),
            invalid,
            "invalid_import",
            Some("/reviews"),
        ),
        (
            "unsupported version",
            edited(&export, |doc| doc["version"] = json!("1.0.0")),
            invalid,
            "invalid_import",
            Some("/version"),
        ),
        (
            "record schema",
            edited(&export, |doc| doc["tasks"][0]["title"] = json!(5)),
            invalid,
            "invalid_import",
            Some("/tasks/0/title"),
        ),
        (
            "cross-record check",
            edited(&export, |doc| {
                doc["tasks"][0]["type_key"] = json!("unknown")
            }),
            invalid,
            "invalid_import",
            Some("/tasks/0/type_key"),
        ),
        (
            "oversized record",
            edited(&export, |doc| {
                doc["goals"][0]["description"] = json!("x".repeat(3 * 1024 * 1024));
            }),
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            None,
        ),
    ];
    for (label, body, status, code, pointer) in cases {
        rejected(&w, raw(&w, body), status, code, pointer, label).await;
    }
}

#[tokio::test]
async fn session_client_fields_are_validated_on_import() {
    let w = world().await;
    let (_, export) =
        exported_with_session(&w, Some(("vibe", "01994a00-0000-7000-8000-000000000001"))).await;
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let cases = [
        (
            "client_session_id",
            "$(rm -rf ~)",
            "/sessions/0/client_session_id",
        ),
        (
            "client_session_id",
            "has space",
            "/sessions/0/client_session_id",
        ),
        ("client", "semi;colon", "/sessions/0/client"),
        ("client", "has space", "/sessions/0/client"),
    ];
    for (field, value, pointer) in cases {
        let body = edited(&export, |doc| doc["sessions"][0][field] = json!(value));
        rejected(
            &w,
            raw(&w, body),
            invalid,
            "invalid_import",
            Some(pointer),
            field,
        )
        .await;
    }
}

#[tokio::test]
async fn session_learnings_are_validated_on_import() {
    let w = world().await;
    let (_, export) = exported_with_session(&w, None).await;
    let body = edited(&export, |doc| {
        doc["sessions"][0]["learnings"] = json!("x".repeat(4_001));
    });
    rejected(
        &w,
        raw(&w, body),
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_import",
        Some("/sessions/0/learnings"),
        "learnings",
    )
    .await;
}
