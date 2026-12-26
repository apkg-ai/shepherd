// The handwritten portability routes (plan/07, plan/13) over REST: export
// streams one snapshot, import stages a streamed upload and commits once.

#[path = "../common/mod.rs"]
mod common;
mod drain;
mod export;
mod import;
mod rejects;
mod upload;

use axum::http::{Method, StatusCode, header};
use common::{Hierarchy, TestRequest, World, seed_hierarchy};
use serde_json::{Value, json};

const IMPORTS: &str = "/api/v1/imports";

/// The seeded hierarchy plus a task document, exported over REST.
async fn seeded_export(w: &World) -> (Hierarchy, Value) {
    let h = seed_hierarchy(w).await;
    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": h.task,
            "kind": "note",
            "title": "Notes",
            "body": "carried across",
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let export = exported(w, &h.project).await;
    (h, export)
}

async fn exported(w: &World, project: &str) -> Value {
    let (status, headers, body) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}/export"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    body
}

/// The seeded hierarchy plus one failed report, with or without client fields, exported.
async fn exported_with_session(w: &World, client: Option<(&str, &str)>) -> (Hierarchy, Value) {
    let h = seed_hierarchy(w).await;
    let (_, _, current) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}", h.project, h.task),
        )
        .send(&w.app)
        .await;
    let revision = current["revision"].as_i64().unwrap();
    let (status, _, grant) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{}/claims", h.project, h.task),
        )
        .header(
            "idempotency-key",
            &uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string(),
        )
        .if_match(revision)
        .json(json!({ "phase": "execute" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let mut report = json!({
        "outcome": "failed",
        "summary": "stuck",
        "failure_reason": "blocked upstream",
        "document_revision_ids": [],
        "links": [],
    });
    if let Some((name, session_id)) = client {
        report["client"] = json!(name);
        report["client_session_id"] = json!(session_id);
    }
    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project),
        )
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(report)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let export = exported(w, &h.project).await;
    (h, export)
}

fn import(w: &World, body: Value) -> TestRequest {
    w.owner(Method::POST, IMPORTS).idempotency().json(body)
}

async fn project_count(w: &World) -> usize {
    let (status, _, body) = w
        .owner(Method::GET, "/api/v1/projects?include_archived=true")
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["items"].as_array().unwrap().len()
}

fn staging_is_empty(w: &World) -> bool {
    std::fs::read_dir(w.store.staging_dir()).map_or(true, |mut entries| entries.next().is_none())
}
