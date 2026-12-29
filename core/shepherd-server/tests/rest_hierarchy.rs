// Projects, goals and task-types over live HTTP: wiring, header plumbing and
// error mapping. Domain semantics are covered by the core v1_* suites.

mod common;

use axum::http::{Method, StatusCode, header};
use common::{World, seed_hierarchy, world};
use serde_json::json;

async fn create_project(w: &World, name: &str) -> String {
    let (status, _, body) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .json(json!({ "name": name }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn get_ok(w: &World, path: &str) -> serde_json::Value {
    let (status, _, body) = w.owner(Method::GET, path).send(&w.app).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn create_goal(w: &World, project: &str, title: &str) -> (String, i64) {
    let (status, _, body) = w
        .owner(Method::POST, &format!("/api/v1/projects/{project}/goals"))
        .idempotency()
        .json(json!({ "title": title }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    (
        body["id"].as_str().unwrap().to_string(),
        body["revision"].as_i64().unwrap(),
    )
}

#[tokio::test]
async fn create_project_returns_201_and_committed_state() {
    let w = world().await;
    let (status, _, body) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .json(json!({ "name": "Shepherd", "description": "hub" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], "Shepherd");
    assert_eq!(body["revision"], 1);
    assert_eq!(body["settings"]["proposal_gate"], true);
    assert_eq!(body["epic_counts"]["total"], 0);
    assert_eq!(body["archives"], json!([]));

    // The mutation response reflects committed state: a fresh GET agrees.
    let id = body["id"].as_str().unwrap();
    let (status, _, fetched) = w
        .owner(Method::GET, &format!("/api/v1/projects/{id}"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched, body);
}

#[tokio::test]
async fn update_requires_if_match_428_400_412_family() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let path = format!("/api/v1/projects/{project}");

    // Missing If-Match -> 428 before anything else.
    let (status, _, body) = w
        .owner(Method::PATCH, &path)
        .idempotency()
        .json(json!({ "name": "Renamed" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
    assert_eq!(body["code"], "precondition_required");

    // Malformed If-Match -> 400.
    let (status, _, body) = w
        .owner(Method::PATCH, &path)
        .idempotency()
        .header("if-match", "1")
        .json(json!({ "name": "Renamed" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "malformed_request");

    // Stale revision -> 412.
    let (status, _, body) = w
        .owner(Method::PATCH, &path)
        .idempotency()
        .if_match(7)
        .json(json!({ "name": "Renamed" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED, "{body}");
    assert_eq!(body["code"], "revision_conflict");

    // Matching revision commits and bumps.
    let (status, _, body) = w
        .owner(Method::PATCH, &path)
        .idempotency()
        .if_match(1)
        .json(json!({ "name": "Renamed" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Renamed");
    assert_eq!(body["revision"], 2);
}

#[tokio::test]
async fn tampered_cursor_is_422_invalid_cursor() {
    let w = world().await;
    create_project(&w, "P").await;
    let (status, _, body) = w
        .owner(Method::GET, "/api/v1/projects?cursor=bm90LWEtY3Vyc29y")
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "invalid_cursor");
}

#[tokio::test]
async fn get_resource_carries_quoted_revision_etag() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let (goal, _) = create_goal(&w, &project, "G").await;

    let (status, headers, _) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::ETAG], "\"1\"");

    let (_, _, updated) = w
        .owner(Method::PATCH, &format!("/api/v1/projects/{project}"))
        .idempotency()
        .if_match(1)
        .json(json!({ "description": "changed" }))
        .send(&w.app)
        .await;
    assert_eq!(updated["revision"], 2);
    let (_, headers, _) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}"))
        .send(&w.app)
        .await;
    assert_eq!(headers[header::ETAG], "\"2\"");

    // Lists carry no resource ETag; goal reads do.
    let (_, headers, _) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{project}/goals/{goal}"),
        )
        .send(&w.app)
        .await;
    assert_eq!(headers[header::ETAG], "\"1\"");
    let (_, headers, _) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}/goals"))
        .send(&w.app)
        .await;
    assert!(!headers.contains_key(header::ETAG));
}

#[tokio::test]
async fn lists_exclude_archived_unless_requested() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let (kept, _) = create_goal(&w, &project, "Kept").await;
    let (archived, revision) = create_goal(&w, &project, "Archived").await;

    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{project}/goals/{archived}/archive"),
        )
        .idempotency()
        .if_match(revision)
        .json(json!({ "reason": "no longer needed" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["archived"], true);
    assert_eq!(body["archives"][0]["reason"], "no longer needed");

    let ids = |body: &serde_json::Value| -> Vec<String> {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, _, default_list) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}/goals"))
        .send(&w.app)
        .await;
    assert_eq!(ids(&default_list), vec![kept.clone()]);
    let (_, _, full_list) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{project}/goals?include_archived=true"),
        )
        .send(&w.app)
        .await;
    assert_eq!(ids(&full_list), vec![kept, archived]);
}

#[tokio::test]
async fn task_type_duplicate_key_and_builtin_rows_are_enforced() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let path = format!("/api/v1/projects/{project}/task-types");

    // Builtins are seeded by project creation.
    let (_, _, listed) = w.owner(Method::GET, &path).send(&w.app).await;
    let keys: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["key"].as_str().unwrap())
        .collect();
    assert!(keys.contains(&"code"), "{keys:?}");

    let (status, _, body) = w
        .owner(Method::POST, &path)
        .idempotency()
        .json(json!({ "key": "review_pass", "label": "Review pass" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["builtin"], false);

    let (status, _, body) = w
        .owner(Method::POST, &path)
        .idempotency()
        .json(json!({ "key": "code", "label": "Duplicate" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

#[tokio::test]
async fn unknown_and_malformed_route_ids_are_404_and_422() {
    let w = world().await;
    let (status, _, body) = w
        .owner(
            Method::GET,
            "/api/v1/projects/00000000-0000-7000-8000-000000000000",
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    let (status, _, body) = w
        .owner(Method::GET, "/api/v1/projects/not-a-uuid")
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
}

#[tokio::test]
async fn whitespace_only_titles_are_rejected_after_trimming() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let (status, _, body) = w
        .owner(Method::POST, &format!("/api/v1/projects/{project}/goals"))
        .idempotency()
        .json(json!({ "title": "   " }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
}

// Both 422 producers point into the request body, the shape forms key on.
#[tokio::test]
async fn validation_errors_point_at_the_body_field_for_schema_and_domain_failures() {
    let w = world().await;
    for (name, origin) in [("", "schema"), ("   ", "domain")] {
        let (status, _, body) = w
            .owner(Method::POST, "/api/v1/projects")
            .idempotency()
            .json(json!({ "name": name }))
            .send(&w.app)
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{origin}: {body}");
        assert_eq!(body["errors"][0]["field"], "/name", "{origin}: {body}");
        assert!(
            body["errors"][0]["message"]
                .as_str()
                .is_some_and(|m| !m.is_empty())
        );
    }
}

#[tokio::test]
async fn agent_cannot_create_projects_but_can_read_them() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let agent = w.agent_token("builder").await;

    let (status, _, body) = w
        .req(Method::POST, "/api/v1/projects")
        .bearer(&agent)
        .idempotency()
        .json(json!({ "name": "Nope" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, _, body) = w
        .req(Method::GET, &format!("/api/v1/projects/{project}"))
        .bearer(&agent)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn oversized_and_wrong_content_type_bodies_are_413_and_415() {
    let w = world().await;

    // Past the 2 MiB generated-validation cap -> 413 payload_too_large.
    let oversized = json!({ "name": "big", "description": "x".repeat(2 * 1024 * 1024) });
    let (status, _, body) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .json(oversized)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
    assert_eq!(body["code"], "payload_too_large");

    // A non-JSON content type -> 415 unsupported_media_type.
    let (status, _, body) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .header("content-type", "text/plain")
        .body_text("name=plain")
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
    assert_eq!(body["code"], "unsupported_media_type");

    // Unknown fields are rejected (additionalProperties: false in the contract).
    let (status, _, body) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .json(json!({ "name": "ok", "surprise": true }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");

    // Syntactically broken JSON -> 400 malformed_request.
    let (status, _, body) = w
        .owner(Method::POST, "/api/v1/projects")
        .idempotency()
        .header("content-type", "application/json")
        .body_text("{ not json")
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "malformed_request");
}

// The hierarchy family honors the Idempotency-Key the gate requires (plan/07):
// a retry replays the sealed 201 body, a reused key with a different body is a
// 409 idempotency_conflict, and no duplicate row is ever written.
#[tokio::test]
async fn create_goal_retries_replay_and_reused_keys_conflict() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let key = uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
    let path = format!("/api/v1/projects/{project}/goals");

    let first = w
        .owner(Method::POST, &path)
        .header("idempotency-key", &key)
        .json(json!({ "title": "G" }))
        .send(&w.app)
        .await;
    assert_eq!(first.0, StatusCode::CREATED, "{}", first.2);

    let retry = w
        .owner(Method::POST, &path)
        .header("idempotency-key", &key)
        .json(json!({ "title": "G" }))
        .send(&w.app)
        .await;
    assert_eq!(retry.0, StatusCode::CREATED, "{}", retry.2);
    assert_eq!(retry.2, first.2, "the retry replays the sealed response");

    let conflict = w
        .owner(Method::POST, &path)
        .header("idempotency-key", &key)
        .json(json!({ "title": "Other" }))
        .send(&w.app)
        .await;
    assert_eq!(conflict.0, StatusCode::CONFLICT, "{}", conflict.2);
    assert_eq!(conflict.2["code"], "idempotency_conflict");

    let (status, _, listed) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}/goals"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_project_at_the_int32_revision_limit_refuses_further_writes() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    sqlx::query("UPDATE projects SET revision = ?1 WHERE id = ?2")
        .bind(i32::MAX)
        .bind(&project)
        .execute(w.store.pool())
        .await
        .unwrap();
    let path = format!("/api/v1/projects/{project}");

    let (status, _, body) = w
        .owner(Method::PATCH, &path)
        .idempotency()
        .if_match(i32::MAX.into())
        .json(json!({ "description": "one more" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "invalid_state");
    let (_, _, current) = w.owner(Method::GET, &path).send(&w.app).await;
    assert_eq!(current["revision"], i32::MAX);
    assert_ne!(current["description"], "one more");
}

#[tokio::test]
async fn project_default_edit_keeps_existing_task_policy() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let policy = |task: &serde_json::Value| {
        json!({
            "revision": task["revision"],
            "status": task["status"],
            "planning_required": task["planning_required"],
            "plan_review": task["plan_review"],
            "work_review": task["work_review"],
        })
    };
    let task_path = format!("/api/v1/projects/{}/tasks/{}", h.project, h.task);
    let history_path = format!("/api/v1/projects/{}/history", h.project);
    let before = policy(&get_ok(&w, &task_path).await);
    let history_before = get_ok(&w, &history_path).await["items"]
        .as_array()
        .unwrap()
        .len();
    let project = get_ok(&w, &format!("/api/v1/projects/{}", h.project)).await;
    let current = &project["settings"];
    let flipped = json!({
        "proposal_gate": !current["proposal_gate"].as_bool().unwrap(),
        "planning_required": !current["planning_required"].as_bool().unwrap(),
        "plan_review": if current["plan_review"] == "none" { "human" } else { "none" },
        "work_review": if current["work_review"] == "agent" { "human" } else { "agent" },
        "memory": current["memory"],
    });

    let (status, _, body) = w
        .owner(Method::PATCH, &format!("/api/v1/projects/{}", h.project))
        .idempotency()
        .if_match(project["revision"].as_i64().unwrap())
        .json(json!({ "settings": flipped }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["settings"], flipped);

    assert_eq!(policy(&get_ok(&w, &task_path).await), before);
    let history = get_ok(&w, &history_path).await;
    let items = history["items"].as_array().unwrap();
    assert_eq!(items.len(), history_before + 1);
    assert_eq!(items[0]["type"], "project.changed");
    assert_eq!(items[0]["resource_id"].as_str(), Some(h.project.as_str()));

    // A task created after the edit starts from the new defaults.
    let (status, _, created) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({ "epic_id": h.epic, "title": "After", "type_key": "code" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["planning_required"], flipped["planning_required"]);
    assert_eq!(created["plan_review"], flipped["plan_review"]);
    assert_eq!(created["work_review"], flipped["work_review"]);
}
