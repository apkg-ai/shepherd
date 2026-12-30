// Memory documents, the runs-last gate and the memory task over live HTTP.
// Domain semantics are covered by the core v1_* suites.

mod common;

use axum::http::{Method, StatusCode};
use common::{World, world};
use serde_json::{Value, json};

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

async fn post(w: &World, path: &str, body: Value) -> (StatusCode, Value) {
    let (status, _, response) = w
        .owner(Method::POST, path)
        .idempotency()
        .json(body)
        .send(&w.app)
        .await;
    (status, response)
}

async fn create_goal(w: &World, project: &str) -> String {
    let (status, body) = post(
        w,
        &format!("/api/v1/projects/{project}/goals"),
        json!({ "title": "G" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn create_epic(w: &World, project: &str, goal: &str) -> String {
    let (status, body) = post(
        w,
        &format!("/api/v1/projects/{project}/epics"),
        json!({ "goal_id": goal, "title": "E" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn get(w: &World, path: &str) -> Value {
    let (status, _, body) = w.owner(Method::GET, path).send(&w.app).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn memory_task(w: &World, project: &str, epic: &str) -> Value {
    let tasks = get(
        w,
        &format!("/api/v1/projects/{project}/tasks?epic_id={epic}&type_key=memory"),
    )
    .await;
    let items = tasks["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{tasks}");
    items[0].clone()
}

#[tokio::test]
async fn memory_document_rules_over_rest() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let documents = format!("/api/v1/projects/{project}/documents");
    let create = |owner_kind: &str, owner_id: &str| {
        json!({
            "owner_kind": owner_kind,
            "owner_id": owner_id,
            "kind": "memory",
            "title": "Project memory",
            "body": "decided things",
            "links": [],
        })
    };

    let (status, memory) = post(&w, &documents, create("project", &project)).await;
    assert_eq!(status, StatusCode::CREATED, "{memory}");
    assert_eq!(memory["kind"], "memory");

    // A second memory document in the project is 409 invalid_state.
    let (status, body) = post(&w, &documents, create("project", &project)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "invalid_state");

    // Owned by an epic it is 422 on kind.
    let goal = create_goal(&w, &project).await;
    let epic = create_epic(&w, &project, &goal).await;
    let (status, body) = post(&w, &documents, create("epic", &epic)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "validation_error");
    assert_eq!(body["errors"][0]["field"], "/kind", "{body}");
}

#[tokio::test]
async fn memory_revision_if_match_conflict_over_rest() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let documents = format!("/api/v1/projects/{project}/documents");
    let (status, memory) = post(
        &w,
        &documents,
        json!({
            "owner_kind": "project",
            "owner_id": project,
            "kind": "memory",
            "title": "Project memory",
            "body": "v1",
            "links": [],
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{memory}");
    let revisions = format!("{documents}/{}/revisions", memory["id"].as_str().unwrap());

    // The first rewrite on revision 1 stores.
    let (status, _, revision) = w
        .owner(Method::POST, &revisions)
        .idempotency()
        .if_match(1)
        .json(json!({ "body": "v2", "links": [] }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{revision}");
    assert_eq!(revision["number"], 2);

    // A second rewrite based on the same revision is 412.
    let (status, _, body) = w
        .owner(Method::POST, &revisions)
        .idempotency()
        .if_match(1)
        .json(json!({ "body": "v3", "links": [] }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED, "{body}");
    assert_eq!(body["code"], "revision_conflict");
}

#[tokio::test]
async fn context_carries_the_memory_revision_only_while_the_setting_is_on() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let goal = create_goal(&w, &project).await;
    let epic = create_epic(&w, &project, &goal).await;
    let (status, task) = post(
        &w,
        &format!("/api/v1/projects/{project}/tasks"),
        json!({ "epic_id": epic, "title": "T", "type_key": "code" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{task}");
    let task_id = task["id"].as_str().unwrap();

    // The project memory with a second revision.
    let documents = format!("/api/v1/projects/{project}/documents");
    let (status, memory) = post(
        &w,
        &documents,
        json!({
            "owner_kind": "project",
            "owner_id": project,
            "kind": "memory",
            "title": "Project memory",
            "body": "v1",
            "links": [],
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{memory}");
    let memory_id = memory["id"].as_str().unwrap();
    let (status, _, second) = w
        .owner(Method::POST, &format!("{documents}/{memory_id}/revisions"))
        .idempotency()
        .if_match(1)
        .json(json!({ "body": "v2", "links": [] }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");

    let context = get(
        &w,
        &format!("/api/v1/projects/{project}/tasks/{task_id}/context"),
    )
    .await;
    let items = context["memory"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{context}");
    assert_eq!(items[0]["id"], second["id"], "{context}");
    assert!(
        context["documents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|doc| doc["document_id"] != json!(memory_id)),
        "{context}"
    );

    // Turning the setting off empties the section.
    let current = get(&w, &format!("/api/v1/projects/{project}")).await;
    let mut settings = current["settings"].clone();
    settings["memory"] = json!(false);
    let (status, _, body) = w
        .owner(Method::PATCH, &format!("/api/v1/projects/{project}"))
        .idempotency()
        .if_match(current["revision"].as_i64().unwrap())
        .json(json!({ "settings": settings }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let context = get(
        &w,
        &format!("/api/v1/projects/{project}/tasks/{task_id}/context"),
    )
    .await;
    assert_eq!(context["memory"], json!([]), "{context}");
}

#[tokio::test]
async fn create_epic_with_default_settings_adds_the_memory_task() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let goal = create_goal(&w, &project).await;
    let epic = create_epic(&w, &project, &goal).await;

    let memory = memory_task(&w, &project, &epic).await;
    assert_eq!(
        memory["title"],
        "Condense this epic's learnings into the project memory"
    );
    assert_eq!(memory["type_key"], "memory");
    assert_eq!(memory["status"], "open");
    assert_eq!(memory["phase"], "execution");
    assert_eq!(memory["planning_required"], false);
    assert_eq!(memory["plan_review"], "human");
    assert_eq!(memory["work_review"], "human");
    assert_eq!(memory["attempt_count"], 0);

    // The epic holds only its memory task.
    let tasks = get(
        &w,
        &format!("/api/v1/projects/{project}/tasks?epic_id={epic}"),
    )
    .await;
    assert_eq!(tasks["items"].as_array().unwrap().len(), 1, "{tasks}");
}

#[tokio::test]
async fn runs_last_task_carries_the_gate_reason_over_rest() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let goal = create_goal(&w, &project).await;
    let epic = create_epic(&w, &project, &goal).await;
    let memory = memory_task(&w, &project, &epic).await;

    // The epic's only task is its memory task, so it never runs yet.
    let task = get(
        &w,
        &format!(
            "/api/v1/projects/{project}/tasks/{}",
            memory["id"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(task["eligibility"]["can_execute"], false, "{task}");
    let reasons = task["eligibility"]["reasons"].as_array().unwrap();
    assert!(
        reasons.iter().any(|reason| {
            reason["code"] == "runs_last"
                && reason["resource_id"] == json!(epic)
                && reason["message"] == "runs last: waits until the epic's other tasks are done"
        }),
        "{reasons:?}"
    );

    // list_work execute filters it out while the gate holds.
    let work = get(
        &w,
        &format!("/api/v1/projects/{project}/work?phase=execute"),
    )
    .await;
    assert_eq!(work["items"], json!([]), "{work}");
}

#[tokio::test]
async fn task_type_runs_last_round_trips_over_rest() {
    let w = world().await;
    let project = create_project(&w, "P").await;
    let path = format!("/api/v1/projects/{project}/task-types");

    let (status, created) = post(
        &w,
        &path,
        json!({ "key": "wrap", "label": "Wrap", "runs_last": true }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["runs_last"], true);
    assert_eq!(created["builtin"], false);

    let listed = get(&w, &path).await;
    let items = listed["items"].as_array().unwrap();
    let by_key = |key: &str| {
        items
            .iter()
            .find(|item| item["key"] == key)
            .unwrap_or_else(|| panic!("missing {key}: {listed}"))
    };
    assert_eq!(by_key("wrap")["runs_last"], true);
    assert_eq!(by_key("memory")["runs_last"], true);
    assert_eq!(by_key("memory")["builtin"], true);
    assert_eq!(by_key("code")["runs_last"], false);
}
