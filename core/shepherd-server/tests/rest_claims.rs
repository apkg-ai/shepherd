// Claims, sessions, work and context over live HTTP: lease plumbing,
// idempotent replay for the replayable command family, and the advisory
// work list. Lease state machines are covered by the core v1_* suites.

mod common;

use axum::http::{Method, StatusCode};
use common::{World, seed_hierarchy, world};
use serde_json::json;
use shepherd_core::model::Clock;

fn claims_path(project: &str, task: &str) -> String {
    format!("/api/v1/projects/{project}/tasks/{task}/claims")
}

async fn claim(w: &World, project: &str, task: &str, key: &str) -> serde_json::Value {
    // If-Match is the task's current revision (plan/07 claim preconditions).
    let (_, _, current) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{project}/tasks/{task}"),
        )
        .send(&w.app)
        .await;
    let revision = current["revision"].as_i64().unwrap();
    let (status, _, body) = w
        .owner(Method::POST, &claims_path(project, task))
        .header("idempotency-key", key)
        .if_match(revision)
        .json(json!({ "phase": "execute" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

fn fresh_key() -> String {
    uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string()
}

#[tokio::test]
async fn claim_grant_includes_context_and_replay_returns_original_lease_even_if_expired() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let key = fresh_key();

    let grant = claim(&w, &h.project, &h.task, &key).await;
    assert_eq!(grant["claim"]["status"], "active");
    assert_eq!(grant["claim"]["phase"], "execute");
    let lease = grant["lease_token"].as_str().unwrap().to_string();
    assert!(!lease.is_empty());
    // The grant carries the full context bundle (plan/07 ClaimGrant).
    assert_eq!(grant["context"]["task"]["id"], json!(h.task));
    assert_eq!(grant["context"]["epic"]["id"], json!(h.epic));
    assert_eq!(grant["context"]["epic"]["task_counts"]["total"], 1);
    assert_eq!(grant["context"]["project"]["id"], json!(h.project));
    assert_eq!(grant["context"]["truncated"], false);

    // Same key and body after expiry: the original lease comes back; the
    // client reads expires_at (plan/07).
    w.clock.advance(chrono::TimeDelta::hours(2));
    let replayed = claim(&w, &h.project, &h.task, &key).await;
    assert_eq!(replayed["lease_token"].as_str().unwrap(), lease);
    assert_eq!(replayed["claim"]["id"], grant["claim"]["id"]);

    // Same key, different body: 409 idempotency_conflict.
    let (status, _, body) = w
        .owner(Method::POST, &claims_path(&h.project, &h.task))
        .header("idempotency-key", &key)
        .if_match(1)
        .json(json!({ "phase": "execute", "ttl_seconds": 120 }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "idempotency_conflict");
}

#[tokio::test]
async fn renew_with_wrong_lease_is_409_lease_invalid_and_missing_lease_is_428() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let renew = format!("/api/v1/projects/{}/claims/{claim_id}/renew", h.project);

    let (status, _, body) = w
        .owner(Method::POST, &renew)
        .idempotency()
        .header("x-lease-token", "not-the-lease")
        .json(json!({}))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "lease_invalid");

    let (status, _, body) = w
        .owner(Method::POST, &renew)
        .idempotency()
        .json(json!({}))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
    assert_eq!(body["code"], "precondition_required");

    // The real lease renews and extends expiry.
    let lease = grant["lease_token"].as_str().unwrap();
    let (status, _, renewed) = w
        .owner(Method::POST, &renew)
        .idempotency()
        .header("x-lease-token", lease)
        .json(json!({ "ttl_seconds": 900 }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{renewed}");
    assert!(
        renewed["expires_at"].as_str().unwrap() > grant["claim"]["expires_at"].as_str().unwrap()
    );
}

#[tokio::test]
async fn renew_without_a_ttl_keeps_the_claims_lease_length() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let (_, _, current) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}", h.project, h.task),
        )
        .send(&w.app)
        .await;
    let (status, _, grant) = w
        .owner(Method::POST, &claims_path(&h.project, &h.task))
        .idempotency()
        .if_match(current["revision"].as_i64().unwrap())
        .json(json!({ "phase": "execute", "ttl_seconds": 900 }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let lease = grant["lease_token"].as_str().unwrap();

    w.clock.advance(chrono::TimeDelta::seconds(1));
    let (status, _, renewed) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/claims/{claim_id}/renew", h.project),
        )
        .idempotency()
        .header("x-lease-token", lease)
        .json(json!({}))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{renewed}");
    let expires_at = chrono::DateTime::parse_from_rfc3339(renewed["expires_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&chrono::Utc);
    assert_eq!(expires_at, w.clock.now() + chrono::TimeDelta::seconds(900));
}

#[tokio::test]
async fn report_uses_lease_not_task_revision() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let lease = grant["lease_token"].as_str().unwrap();

    // No If-Match anywhere: the lease token authorizes the report (plan/07).
    // A failed report needs no task-owned revisions (plan/03).
    let (status, _, session) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project),
        )
        .idempotency()
        .header("x-lease-token", lease)
        .json(json!({
            "outcome": "failed",
            "summary": "ran out of context",
            "failure_reason": "needs another attempt",
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    assert_eq!(session["task_id"], json!(h.task));
    assert_eq!(session["outcome"], "failed");
    assert_eq!(session["phase"], "execute");

    // The spent lease no longer authorizes anything.
    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/claims/{claim_id}/release", h.project),
        )
        .idempotency()
        .header("x-lease-token", lease)
        .json(json!({}))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "lease_invalid");
}

#[tokio::test]
async fn list_work_is_advisory_and_eligibility_scoped() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let work = format!("/api/v1/projects/{}/work", h.project);

    // Planning is not required, so the plan queue is empty and the execute
    // queue offers the task.
    let (status, _, plan_queue) = w
        .owner(Method::GET, &format!("{work}?phase=plan"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{plan_queue}");
    assert_eq!(plan_queue["items"], json!([]));

    let (_, _, execute_queue) = w
        .owner(Method::GET, &format!("{work}?phase=execute"))
        .send(&w.app)
        .await;
    assert_eq!(execute_queue["items"][0]["id"], json!(h.task));
    assert_eq!(
        execute_queue["items"][0]["eligibility"]["can_execute"],
        true
    );

    // Claiming re-checks eligibility: the claimed task leaves the queue.
    claim(&w, &h.project, &h.task, &fresh_key()).await;
    let (_, _, after_claim) = w
        .owner(Method::GET, &format!("{work}?phase=execute"))
        .send(&w.app)
        .await;
    assert_eq!(after_claim["items"], json!([]));

    // The phase parameter is required by the contract.
    let (status, _, body) = w.owner(Method::GET, &work).send(&w.app).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

#[tokio::test]
async fn task_sessions_http_newest_first() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;

    for summary in ["first", "second"] {
        let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
        let claim_id = grant["claim"]["id"].as_str().unwrap();
        let lease = grant["lease_token"].as_str().unwrap();
        let (status, _, body) = w
            .owner(
                Method::POST,
                &format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project),
            )
            .idempotency()
            .header("x-lease-token", lease)
            .json(json!({
                "outcome": "failed",
                "summary": summary,
                "failure_reason": "retrying",
                "document_revision_ids": [],
                "links": [],
            }))
            .send(&w.app)
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        w.clock.advance(chrono::TimeDelta::minutes(5));
    }

    let (status, _, sessions) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}/sessions", h.project, h.task),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{sessions}");
    let summaries: Vec<&str> = sessions["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["summary"].as_str().unwrap())
        .collect();
    assert_eq!(summaries, vec!["second", "first"], "newest first");
}

#[tokio::test]
async fn context_endpoint_returns_caller_scoped_bundle() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let (status, _, bundle) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}/context", h.project, h.task),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(bundle["task"]["id"], json!(h.task));
    assert_eq!(bundle["goal"]["id"], json!(h.goal));
    assert!(
        bundle["task"]["eligibility"]["can_execute"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(bundle["selected_plan"], json!([]));
    assert_eq!(bundle["truncated"], false);
    assert_eq!(bundle["continuation_paths"], json!([]));
}

#[tokio::test]
async fn context_over_budget_is_422_with_continuation() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    // Plan selection requires a planning task.
    let (status, _, planned) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({
            "epic_id": h.epic,
            "title": "Planned",
            "type_key": "code",
            "planning_required": true,
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{planned}");
    let task = planned["id"].as_str().unwrap().to_string();

    // A selected plan of 65,536 four-byte scalars serializes past the 256 KiB
    // context budget on its own (plan/05): mandatory fields + plan cannot fit.
    let body: String = "\u{1F980}".repeat(65_536);
    let (status, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": task,
            "kind": "plan",
            "title": "Oversized plan",
            "body": body,
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{document}");
    let revision = document["latest_revision_id"].as_str().unwrap();

    let (_, _, current) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{task}", h.project),
        )
        .send(&w.app)
        .await;
    let (status, _, selected) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/plan", h.project),
        )
        .idempotency()
        .if_match(current["revision"].as_i64().unwrap())
        .json(json!({ "document_revision_id": revision }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{selected}");

    let (status, _, body) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{task}/context", h.project),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "context_too_large");
    assert!(
        body["detail"]
            .as_str()
            .unwrap()
            .contains("document-revisions"),
        "continuation path points at getDocumentRevision: {body}"
    );
}

#[tokio::test]
async fn claim_with_unassemblable_context_releases_the_lease() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    // Same oversized-selected-plan state as the context-budget test.
    let (_, _, planned) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({
            "epic_id": h.epic,
            "title": "Oversized",
            "type_key": "code",
            "planning_required": true,
        }))
        .send(&w.app)
        .await;
    let task = planned["id"].as_str().unwrap().to_string();
    let body: String = "\u{1F980}".repeat(65_536);
    let (_, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": task,
            "kind": "plan",
            "title": "Oversized plan",
            "body": body,
            "links": [],
        }))
        .send(&w.app)
        .await;
    let revision = document["latest_revision_id"].as_str().unwrap();
    let (_, _, current) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{task}", h.project),
        )
        .send(&w.app)
        .await;
    let (status, _, selected) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/plan", h.project),
        )
        .idempotency()
        .if_match(current["revision"].as_i64().unwrap())
        .json(json!({ "document_revision_id": revision }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{selected}");

    // The claim commits, context assembly fails, and the handler releases the
    // lease so the task does not stay locked behind an undeliverable grant.
    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/claims", h.project),
        )
        .idempotency()
        .if_match(selected["revision"].as_i64().unwrap())
        .json(json!({ "phase": "plan" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "context_too_large");

    let (_, _, active) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/claims?active=true", h.project),
        )
        .send(&w.app)
        .await;
    assert_eq!(active["items"], json!([]), "no lease stays active");
    let (_, _, all) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/claims", h.project),
        )
        .send(&w.app)
        .await;
    assert_eq!(all["items"][0]["status"], "released");
}

#[tokio::test]
async fn corrupt_session_phase_is_integrity_failure_not_panic() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let mut conn = w.store.pool().acquire().await.unwrap();
    sqlx::raw_sql("PRAGMA ignore_check_constraints = ON")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, started_at, ended_at, \
         outcome, summary, failure_reason, document_revision_ids, links) \
         VALUES (?1, ?2, ?3, ?4, 'review', ?5, ?5, 'succeeded', '', '', '[]', '[]')",
    )
    .bind(uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind(&h.task)
    .bind(uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind({
        let (_, _, principal) = w.owner(Method::GET, "/api/v1/principal").send(&w.app).await;
        principal["id"].as_str().unwrap().to_string()
    })
    .bind("2026-09-14T00:00:00.000Z")
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);

    let (status, _, body) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}/sessions", h.project, h.task),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "integrity_failure");
}

#[tokio::test]
async fn replayed_claim_with_failing_context_keeps_the_original_lease() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    // A planning task with a small plan: the first claim succeeds normally.
    let (_, _, planned) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({
            "epic_id": h.epic,
            "title": "Planned",
            "type_key": "code",
            "planning_required": true,
        }))
        .send(&w.app)
        .await;
    let task = planned["id"].as_str().unwrap().to_string();
    let (_, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": task,
            "kind": "plan",
            "title": "Plan",
            "body": "small plan",
            "links": [],
        }))
        .send(&w.app)
        .await;
    let document_id = document["id"].as_str().unwrap().to_string();

    let key = fresh_key();
    let (status, _, grant) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/claims", h.project),
        )
        .header("idempotency-key", &key)
        .if_match(planned["revision"].as_i64().unwrap())
        .json(json!({ "phase": "plan" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");

    // Selecting an oversized plan afterwards makes context assembly fail.
    let (_, _, big) = w
        .owner(
            Method::POST,
            &format!(
                "/api/v1/projects/{}/documents/{document_id}/revisions",
                h.project
            ),
        )
        .idempotency()
        .if_match(1)
        .json(json!({ "body": "\u{1F980}".repeat(65_536), "links": [] }))
        .send(&w.app)
        .await;
    let (_, _, current) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{task}", h.project),
        )
        .send(&w.app)
        .await;
    let (status, _, selected) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/plan", h.project),
        )
        .idempotency()
        .if_match(current["revision"].as_i64().unwrap())
        .json(json!({ "document_revision_id": big["id"] }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{selected}");

    // The replay now fails context assembly, but the original lease must
    // survive: it belongs to the holder, not to this retry.
    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/claims", h.project),
        )
        .header("idempotency-key", &key)
        .if_match(planned["revision"].as_i64().unwrap())
        .json(json!({ "phase": "plan" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "context_too_large");

    let (_, _, active) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/claims?active=true", h.project),
        )
        .send(&w.app)
        .await;
    assert_eq!(active["items"][0]["id"], grant["claim"]["id"], "{active}");
    assert_eq!(active["items"][0]["status"], "active");
}

#[tokio::test]
async fn the_sweeper_closes_lapsed_claims_batch_after_batch() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    w.clock.advance(chrono::TimeDelta::hours(1));

    // A batch of one comes back full, so the loop runs a second, empty one.
    let closed = shepherd_server::sweeper::sweep_expired_claims(&w.store, 1)
        .await
        .unwrap();
    assert_eq!(closed, 1);
    let status: String = sqlx::query_scalar("SELECT status FROM claims WHERE id = ?1")
        .bind(grant["claim"]["id"].as_str().unwrap())
        .fetch_one(w.store.pool())
        .await
        .unwrap();
    assert_eq!(status, "expired");
}

#[tokio::test]
async fn a_sql_revision_bump_past_the_int32_limit_rolls_the_command_back() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    sqlx::query("UPDATE tasks SET revision = ?1 WHERE id = ?2")
        .bind(i32::MAX)
        .bind(&h.task)
        .execute(w.store.pool())
        .await
        .unwrap();

    // Claiming bumps the task in SQL rather than through Revision::next.
    let (status, _, body) = w
        .owner(Method::POST, &claims_path(&h.project, &h.task))
        .idempotency()
        .if_match(i32::MAX.into())
        .json(json!({ "phase": "execute" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "invalid_state");
    let claims: i64 = sqlx::query_scalar("SELECT count(*) FROM claims")
        .fetch_one(w.store.pool())
        .await
        .unwrap();
    assert_eq!(claims, 0);
}

#[tokio::test]
async fn listing_claims_of_an_unknown_project_is_404_before_cursor_checks() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let (status, _, body) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/claims", h.project),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let unknown = fresh_key();
    for query in ["", "?cursor=not-a-cursor"] {
        let (status, _, body) = w
            .owner(
                Method::GET,
                &format!("/api/v1/projects/{unknown}/claims{query}"),
            )
            .send(&w.app)
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{query}: {body}");
    }
}

#[tokio::test]
async fn the_largest_context_that_succeeds_fits_the_wire_budget() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let (status, _, planned) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({
            "epic_id": h.epic,
            "title": "Planned",
            "type_key": "code",
            "planning_required": true,
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{planned}");
    let task = planned["id"].as_str().unwrap().to_string();
    let (status, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": task,
            "kind": "plan",
            "title": "Plan",
            "body": "seed",
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{document}");
    let revision = document["latest_revision_id"].as_str().unwrap().to_string();
    let (status, _, selected) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks/{task}/plan", h.project),
        )
        .idempotency()
        .if_match(planned["revision"].as_i64().unwrap())
        .json(json!({ "document_revision_id": revision }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{selected}");

    // The audit's probe: resize the pinned plan offline and read the context.
    let context_at = async |scalars: usize| {
        sqlx::query("UPDATE document_revisions SET body = ?1 WHERE id = ?2")
            .bind("\u{1F980}".repeat(scalars))
            .bind(&revision)
            .execute(w.store.pool())
            .await
            .unwrap();
        w.owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{task}/context", h.project),
        )
        .send_raw(&w.app)
        .await
    };
    let (mut fits, mut overflows) = (0, 65_536);
    while overflows - fits > 1 {
        let middle = (fits + overflows) / 2;
        match context_at(middle).await.0 {
            StatusCode::OK => fits = middle,
            StatusCode::UNPROCESSABLE_ENTITY => overflows = middle,
            other => panic!("unexpected {other} at {middle} scalars"),
        }
    }
    let (status, body) = context_at(fits).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.len() <= shepherd_core::queries::CONTEXT_BUDGET_BYTES,
        "{} bytes at {fits} scalars",
        body.len()
    );
}

#[tokio::test]
async fn the_sweeper_stops_once_shutdown_fires() {
    let w = world().await;
    let shutdown = shepherd_server::shutdown::Shutdown::default();
    let sweeper = shepherd_server::sweeper::spawn_claim_sweeper(
        w.store.clone(),
        shutdown.clone(),
        shepherd_server::sweeper::SweepSchedule::DEFAULT,
    );
    shutdown.trigger();
    tokio::time::timeout(std::time::Duration::from_secs(5), sweeper)
        .await
        .expect("the sweeper must stop on shutdown")
        .unwrap();
}

#[tokio::test]
async fn flagged_type_report_requires_the_pull_request_url_over_http() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let types_path = format!("/api/v1/projects/{}/task-types", h.project);

    // The flag rides the task type endpoints: patch the builtin code type.
    let (_, _, types) = w.owner(Method::GET, &types_path).send(&w.app).await;
    let code = types["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["key"] == "code")
        .unwrap()
        .clone();
    let code_id = code["id"].as_str().unwrap();
    let (status, _, patched) = w
        .owner(Method::PATCH, &format!("{types_path}/{code_id}"))
        .idempotency()
        .if_match(code["revision"].as_i64().unwrap())
        .json(json!({ "requires_pull_request": true }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["requires_pull_request"], json!(true));
    assert_eq!(
        patched["revision"].as_i64().unwrap(),
        code["revision"].as_i64().unwrap() + 1
    );

    // A task-owned finding to cite, then an execute claim.
    let (_, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": h.task,
            "kind": "finding",
            "title": "Findings",
            "body": "evidence",
            "links": [],
        }))
        .send(&w.app)
        .await;
    let revision = document["latest_revision_id"].as_str().unwrap();
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    // The grant's context carries the flag without a listTaskTypes call.
    assert_eq!(grant["context"]["pull_request_required"], json!(true));
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let lease = grant["lease_token"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);

    // Without the URL: 422 validation_error pointing at /pull_request_url.
    let (status, _, body) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", lease)
        .json(json!({
            "outcome": "succeeded",
            "summary": "done",
            "document_revision_ids": [revision],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
    assert_eq!(body["errors"][0]["field"], "/pull_request_url");

    // With the URL: 201, and the session carries it.
    let (status, _, session) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", lease)
        .json(json!({
            "outcome": "succeeded",
            "summary": "done",
            "pull_request_url": "https://example.com/pr/42",
            "document_revision_ids": [revision],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    assert_eq!(
        session["pull_request_url"],
        json!("https://example.com/pr/42")
    );

    // The sessions list shows the stored URL.
    let (_, _, sessions) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}/sessions", h.project, h.task),
        )
        .send(&w.app)
        .await;
    assert_eq!(
        sessions["items"][0]["pull_request_url"],
        json!("https://example.com/pr/42")
    );
}

#[tokio::test]
async fn an_empty_pull_request_url_is_refused_on_any_report() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    assert_eq!(grant["context"]["pull_request_required"], json!(false));
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, body) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "failed",
            "summary": "stuck",
            "failure_reason": "blocked upstream",
            "pull_request_url": "",
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["errors"][0]["field"], "/pull_request_url");
}

#[tokio::test]
async fn report_with_a_client_session_returns_201_and_lists_it() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, session) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "failed",
            "summary": "stuck",
            "failure_reason": "blocked upstream",
            "client": "vibe",
            "client_session_id": "01994a00-0000-7000-8000-000000000001",
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    assert_eq!(session["client"], json!("vibe"));
    assert_eq!(
        session["client_session_id"],
        json!("01994a00-0000-7000-8000-000000000001")
    );

    // The sessions list shows the stored client session.
    let (_, _, sessions) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}/sessions", h.project, h.task),
        )
        .send(&w.app)
        .await;
    assert_eq!(sessions["items"][0]["client"], json!("vibe"));
    assert_eq!(
        sessions["items"][0]["client_session_id"],
        json!("01994a00-0000-7000-8000-000000000001")
    );
}

#[tokio::test]
async fn report_with_only_a_client_is_422_on_client_session_id() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, body) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "failed",
            "summary": "stuck",
            "failure_reason": "blocked upstream",
            "client": "vibe",
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
    assert_eq!(body["errors"][0]["field"], "/client_session_id");
}

#[tokio::test]
async fn report_with_a_shell_metacharacter_in_the_client_session_id_is_422() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, body) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "failed",
            "summary": "stuck",
            "failure_reason": "blocked upstream",
            "client": "vibe",
            "client_session_id": "$(rm -rf ~)",
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
    assert_eq!(body["errors"][0]["field"], "/client_session_id");
}

#[tokio::test]
async fn report_with_an_empty_client_is_422_on_client() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, body) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "failed",
            "summary": "stuck",
            "failure_reason": "blocked upstream",
            "client": "",
            "client_session_id": "01994a00-0000-7000-8000-000000000001",
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
    assert_eq!(body["errors"][0]["field"], "/client");
}

#[tokio::test]
async fn report_with_learnings_returns_them_on_the_session() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let (_, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": h.task,
            "kind": "finding",
            "title": "Findings",
            "body": "evidence",
            "links": [],
        }))
        .send(&w.app)
        .await;
    let revision = document["latest_revision_id"].as_str().unwrap();
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, session) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "succeeded",
            "summary": "done",
            "learnings": "mind the gap",
            "document_revision_ids": [revision],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    assert_eq!(session["learnings"], json!("mind the gap"));

    // The sessions list shows the stored learnings.
    let (_, _, sessions) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/tasks/{}/sessions", h.project, h.task),
        )
        .send(&w.app)
        .await;
    assert_eq!(sessions["items"][0]["learnings"], json!("mind the gap"));
}

#[tokio::test]
async fn report_with_over_long_learnings_is_422_naming_learnings() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let grant = claim(&w, &h.project, &h.task, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let report_path = format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project);
    let (status, _, body) = w
        .owner(Method::POST, &report_path)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "succeeded",
            "summary": "done",
            "learnings": "x".repeat(4_001),
            "document_revision_ids": [],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
    assert_eq!(body["errors"][0]["field"], "/learnings");
}

#[tokio::test]
async fn context_lists_a_siblings_accepted_learnings_and_memory_off_empties_it() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    // This test is about learnings: turn the memory setting on (the shared
    // seed turns it off).
    let (_, _, project) = w
        .owner(Method::GET, &format!("/api/v1/projects/{}", h.project))
        .send(&w.app)
        .await;
    let (status, _, _) = w
        .owner(Method::PATCH, &format!("/api/v1/projects/{}", h.project))
        .idempotency()
        .if_match(project["revision"].as_i64().unwrap())
        .json(json!({
            "settings": {
                "proposal_gate": project["settings"]["proposal_gate"],
                "planning_required": project["settings"]["planning_required"],
                "plan_review": project["settings"]["plan_review"],
                "work_review": project["settings"]["work_review"],
                "memory": true,
            }
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    // A sibling task in the same epic.
    let (status, _, sibling) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({ "epic_id": h.epic, "title": "S", "type_key": "code" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{sibling}");
    let sibling = sibling["id"].as_str().unwrap().to_string();
    let (_, _, document) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/documents", h.project),
        )
        .idempotency()
        .json(json!({
            "owner_kind": "task",
            "owner_id": sibling,
            "kind": "finding",
            "title": "Findings",
            "body": "evidence",
            "links": [],
        }))
        .send(&w.app)
        .await;
    let revision = document["latest_revision_id"].as_str().unwrap();
    let grant = claim(&w, &h.project, &sibling, &fresh_key()).await;
    let claim_id = grant["claim"]["id"].as_str().unwrap();
    let (status, _, session) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/claims/{claim_id}/report", h.project),
        )
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "succeeded",
            "summary": "done",
            "learnings": "sibling notes",
            "document_revision_ids": [revision],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");

    let context_path = format!("/api/v1/projects/{}/tasks/{}/context", h.project, h.task);
    // Pending review: the learnings are not accepted yet.
    let (_, _, context) = w.owner(Method::GET, &context_path).send(&w.app).await;
    assert_eq!(context["epic_learnings"], json!([]));

    // The owner approves the pending work submission.
    let (_, _, listed) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/submissions", h.project),
        )
        .send(&w.app)
        .await;
    let submission = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["task_id"] == json!(sibling.clone()))
        .unwrap()
        .clone();
    let submission_id = submission["id"].as_str().unwrap();
    let (status, _, _) = w
        .owner(
            Method::POST,
            &format!(
                "/api/v1/projects/{}/submissions/{submission_id}/reviews",
                h.project
            ),
        )
        .idempotency()
        .if_match(submission["revision"].as_i64().unwrap())
        .json(json!({ "decision": "approve", "reason": "looks right" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED);

    // Accepted: the context now carries the sibling's learnings.
    let (_, _, context) = w.owner(Method::GET, &context_path).send(&w.app).await;
    assert_eq!(context["epic_learnings"][0]["body"], json!("sibling notes"));
    assert_eq!(context["epic_learnings"][0]["task_id"], json!(sibling));

    // Memory off: the same context carries no learnings.
    let (_, _, project) = w
        .owner(Method::GET, &format!("/api/v1/projects/{}", h.project))
        .send(&w.app)
        .await;
    let (status, _, patched) = w
        .owner(Method::PATCH, &format!("/api/v1/projects/{}", h.project))
        .idempotency()
        .if_match(project["revision"].as_i64().unwrap())
        .json(json!({
            "settings": {
                "proposal_gate": project["settings"]["proposal_gate"],
                "planning_required": project["settings"]["planning_required"],
                "plan_review": project["settings"]["plan_review"],
                "work_review": project["settings"]["work_review"],
                "memory": false,
            }
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["settings"]["memory"], json!(false));
    let (_, _, context) = w.owner(Method::GET, &context_path).send(&w.app).await;
    assert_eq!(context["epic_learnings"], json!([]));
    let (_, _, project) = w
        .owner(Method::GET, &format!("/api/v1/projects/{}", h.project))
        .send(&w.app)
        .await;
    assert_eq!(project["settings"]["memory"], json!(false));
}
