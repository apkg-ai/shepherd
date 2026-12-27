use std::sync::atomic::Ordering;

use axum::http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use shepherd_core::storage::failpoint;
use tower::ServiceExt;

use super::common::{seed_hierarchy, world};
use super::seeded_export;

#[tokio::test]
async fn the_export_matches_the_export_schema() {
    let w = world().await;
    let (h, export) = seeded_export(&w).await;
    let schema: Value = serde_json::from_str(include_str!(
        "../../../../plan/contracts/export.schema.json"
    ))
    .unwrap();
    let validator = jsonschema_067::options()
        .should_validate_formats(true)
        .build(&schema)
        .unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&export)
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(export["project"]["id"], h.project);
    assert_eq!(export["tasks"][0]["id"], h.task);
    assert_eq!(export["documents"].as_array().unwrap().len(), 1);
    assert_eq!(export["document_revisions"].as_array().unwrap().len(), 1);
    assert!(
        !export["events"].as_array().unwrap().is_empty(),
        "any creation writes an event"
    );
}

#[tokio::test]
async fn only_the_owner_exports() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let path = format!("/api/v1/projects/{}/export", h.project);
    let agent = w.agent_token("exporter").await;
    let (status, _, body) = w.req(Method::GET, &path).bearer(&agent).send(&w.app).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "forbidden");
    let (status, _, body) = w.req(Method::GET, &path).send(&w.app).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
}

#[tokio::test]
async fn unknown_and_malformed_projects_are_refused() {
    let w = world().await;
    let (status, _, body) = w
        .owner(
            Method::GET,
            "/api/v1/projects/01994a00-0000-7000-8000-000000000001/export",
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "not_found");
    let (status, _, body) = w
        .owner(Method::GET, "/api/v1/projects/not-a-uuid/export")
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
}

#[tokio::test]
async fn a_failure_mid_export_cuts_the_body_short() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    w.store
        .failpoint
        .store(failpoint::EXPORT_PAGE, Ordering::Relaxed);
    let request = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/export", h.project),
        )
        .build();
    let response = w.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.into_body().collect().await.is_err());
}
