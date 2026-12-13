// A06/A07 for every contract operation: credentials, roles, Origin, Host and
// CSRF are refused before any state changes, and the owner is not.

use axum::http::{Method, StatusCode, header};
use serde_json::Value;
use shepherd_core::storage::testing::table_contents;
use uuid::Uuid;

use crate::common::{TestRequest, World, world};
use crate::operations::{Operation, body, operations, url};
use crate::seeded::{BrowserLogin, ORIGIN, Seeded, browser_login, seed};

type Snapshot = Vec<(String, Vec<String>)>;

async fn snapshot(w: &World) -> Snapshot {
    let mut conn = w.store.pool().acquire().await.unwrap();
    table_contents(&mut conn).await
}

/// The If-Match value for a URL: the revision of its last id's resource, read
/// from the resource or, without a GET route, from its collection.
async fn route_revision(w: &World, url: &str) -> i64 {
    let path = url.split('?').next().unwrap();
    let segments: Vec<&str> = path.split('/').collect();
    let last = segments
        .iter()
        .rposition(|segment| Uuid::parse_str(segment).is_ok())
        .unwrap();
    let (status, _, resource) = w
        .owner(Method::GET, &segments[..=last].join("/"))
        .send(&w.app)
        .await;
    if status == StatusCode::OK {
        return resource["revision"].as_i64().unwrap();
    }
    let collection = segments[..last].join("/");
    let (status, _, page) = w.owner(Method::GET, &collection).send(&w.app).await;
    assert_eq!(status, StatusCode::OK, "{collection}: {page}");
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == segments[last])
        .unwrap_or_else(|| panic!("{url}: no revision for {}", segments[last]))["revision"]
        .as_i64()
        .unwrap()
}

/// `op` with every header and body it requires, so only the credential can
/// decide the answer.
async fn full_request(w: &World, s: &Seeded, op: &Operation) -> TestRequest {
    let url = url(op, s);
    let mut request = w.req(op.method.clone(), &url);
    if op.needs("idempotency-key") {
        request = request.idempotency();
    }
    if op.needs("if-match") {
        request = request.if_match(route_revision(w, &url).await);
    }
    if op.needs("x-lease-token") {
        request = request.header("x-lease-token", "not-the-lease");
    }
    match body(op, s) {
        Some(value) => request.json(value),
        None => request,
    }
}

async fn send(request: TestRequest, w: &World) -> (StatusCode, Value) {
    let (status, bytes) = request.send_raw(&w.app).await;
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn assert_refused(
    w: &World,
    op: &Operation,
    request: TestRequest,
    expected: (StatusCode, &str),
    before: &Snapshot,
) {
    let (status, problem) = send(request, w).await;
    assert_eq!(
        (status, problem["code"].as_str().unwrap_or_default()),
        expected,
        "{}: {problem}",
        op.id
    );
    assert_eq!(&snapshot(w).await, before, "{} changed state", op.id);
}

async fn setup() -> (World, Seeded, Vec<Operation>) {
    let w = world().await;
    let s = seed(&w).await;
    (w, s, operations())
}

#[tokio::test]
async fn every_operation_but_login_and_health_needs_a_credential() {
    let (w, s, ops) = setup().await;
    let before = snapshot(&w).await;
    for op in ops.iter().filter(|op| !op.is_public()) {
        let request = full_request(&w, &s, op).await;
        let expected = (StatusCode::UNAUTHORIZED, "unauthenticated");
        assert_refused(&w, op, request, expected, &before).await;
    }
}

#[tokio::test]
async fn a_revoked_agent_is_refused_by_every_operation() {
    let (w, s, ops) = setup().await;
    let before = snapshot(&w).await;
    for op in ops.iter().filter(|op| !op.is_public()) {
        let request = full_request(&w, &s, op).await.bearer(&s.revoked);
        let expected = (StatusCode::UNAUTHORIZED, "unauthenticated");
        assert_refused(&w, op, request, expected, &before).await;
    }
}

#[tokio::test]
async fn agents_are_refused_every_owner_only_operation_the_owner_may_perform() {
    let (w, s, ops) = setup().await;
    for op in ops.iter().filter(|op| op.role == "human") {
        let before = snapshot(&w).await;
        let request = full_request(&w, &s, op).await.bearer(&s.agent);
        // A bearer caller has no browser session to delete (require_session!).
        let expected = if op.id == "deleteBrowserSession" {
            (StatusCode::NOT_FOUND, "not_found")
        } else {
            (StatusCode::FORBIDDEN, "forbidden")
        };
        assert_refused(&w, op, request, expected, &before).await;

        // The same request from the owner succeeds, so only the role refused it.
        let owner = if op.id == "deleteBrowserSession" {
            let login = browser_login(&w).await;
            request_with_cookie(&w, &s, op, &login, Some(ORIGIN), true).await
        } else {
            full_request(&w, &s, op).await.bearer(&w.owner_token)
        };
        let (status, value) = send(owner, &w).await;
        assert!(status.is_success(), "owner {}: {status} {value}", op.id);
    }
}

async fn request_with_cookie(
    w: &World,
    s: &Seeded,
    op: &Operation,
    login: &BrowserLogin,
    origin: Option<&str>,
    csrf: bool,
) -> TestRequest {
    let mut request = full_request(w, s, op)
        .await
        .header(header::COOKIE.as_str(), &login.cookie);
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN.as_str(), origin);
    }
    if csrf {
        request = request.header("x-csrf-token", &login.csrf);
    }
    request
}

#[tokio::test]
async fn cookie_mutations_need_an_allowed_origin_and_the_exact_csrf_token() {
    let (w, s, ops) = setup().await;
    let login = browser_login(&w).await;
    let before = snapshot(&w).await;
    let forbidden = (StatusCode::FORBIDDEN, "forbidden");
    for op in ops.iter().filter(|op| op.mutates() && !op.is_public()) {
        let no_origin = request_with_cookie(&w, &s, op, &login, None, true).await;
        assert_refused(&w, op, no_origin, forbidden, &before).await;
        let no_csrf = request_with_cookie(&w, &s, op, &login, Some(ORIGIN), false).await;
        assert_refused(&w, op, no_csrf, forbidden, &before).await;
        let wrong_csrf = request_with_cookie(&w, &s, op, &login, Some(ORIGIN), false)
            .await
            .header("x-csrf-token", "not-the-csrf-token");
        assert_refused(&w, op, wrong_csrf, forbidden, &before).await;
        let foreign = Some("http://evil.example");
        let foreign = request_with_cookie(&w, &s, op, &login, foreign, true).await;
        assert_refused(&w, op, foreign, forbidden, &before).await;
    }
}

#[tokio::test]
async fn a_foreign_origin_is_refused_even_with_the_owner_bearer() {
    let (w, s, ops) = setup().await;
    let before = snapshot(&w).await;
    for op in ops.iter().filter(|op| op.template.starts_with("/api/")) {
        let request = full_request(&w, &s, op)
            .await
            .bearer(&w.owner_token)
            .header(
                header::ORIGIN.as_str(),
                "http://127.0.0.1:7437.evil.example",
            );
        let expected = (StatusCode::FORBIDDEN, "forbidden");
        assert_refused(&w, op, request, expected, &before).await;
    }
}

#[tokio::test]
async fn every_route_refuses_a_host_outside_the_allowlist() {
    let (w, s, ops) = setup().await;
    let before = snapshot(&w).await;
    for op in &ops {
        let request = full_request(&w, &s, op)
            .await
            .bearer(&w.owner_token)
            .host("attacker.example:7437");
        let expected = (StatusCode::BAD_REQUEST, "malformed_request");
        assert_refused(&w, op, request, expected, &before).await;
    }
}
