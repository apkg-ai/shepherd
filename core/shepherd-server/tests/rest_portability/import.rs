use std::collections::{BTreeMap, BTreeSet};

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use super::common::{load_spec, validate_against, world};
use super::{
    IMPORTS, exported_with_session, import, project_count, seeded_export, staging_is_empty,
};

const ORIGIN: &str = "http://127.0.0.1:7437";

/// Every id the import must remap: each record's own id, each session's
/// historical claim id, and every UUID an event carries (event ids are
/// decimal strings, not UUIDs).
fn record_ids(export: &Value) -> BTreeSet<String> {
    let mut ids = BTreeSet::from([export["project"]["id"].as_str().unwrap().to_string()]);
    for (member, records) in export.as_object().unwrap() {
        let Some(records) = records.as_array() else {
            continue;
        };
        for record in records {
            if member == "events" {
                for field in ["project_id", "actor_id", "command_id", "resource_id"] {
                    ids.insert(record[field].as_str().unwrap().to_string());
                }
                for id in record["affected_ids"].as_array().unwrap() {
                    ids.insert(id.as_str().unwrap().to_string());
                }
                continue;
            }
            ids.insert(record["id"].as_str().unwrap().to_string());
            if member == "sessions" {
                ids.insert(record["claim_id"].as_str().unwrap().to_string());
            }
        }
    }
    ids
}

fn id_map(result: &Value) -> BTreeMap<String, String> {
    result["id_map"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let id = |key: &str| entry[key].as_str().unwrap().to_string();
            (id("old_id"), id("new_id"))
        })
        .collect()
}

#[tokio::test]
async fn an_import_creates_a_project_and_streams_its_complete_id_map() {
    let w = world().await;
    let (h, export) = seeded_export(&w).await;
    let (status, headers, result) = import(&w, export.clone()).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    validate_against(&load_spec(), "#/components/schemas/ImportResult", &result);

    let map = id_map(&result);
    assert_eq!(
        map.keys().cloned().collect::<BTreeSet<_>>(),
        record_ids(&export)
    );
    let project = &map[&h.project];
    assert_eq!(result["project_id"], *project);

    let (status, _, copy) = w
        .owner(Method::GET, &format!("/api/v1/projects/{project}"))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    assert_eq!(copy["name"], export["project"]["name"]);
    assert!(staging_is_empty(&w));
}

#[tokio::test]
async fn an_import_carries_the_event_history_then_its_own_events() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let source = export["events"].as_array().unwrap().clone();
    assert!(!source.is_empty(), "any creation writes an event");
    let (status, _, result) = import(&w, export.clone()).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let project = result["project_id"].as_str().unwrap();
    let (status, _, history) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{project}/history?limit=200"),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{history}");
    let items = history["items"].as_array().unwrap();
    // One system.import event per resource; revisions, actors and the
    // history itself get none.
    let imported = 1 + [
        "goals",
        "epics",
        "tasks",
        "task_types",
        "dependencies",
        "submissions",
        "sessions",
        "documents",
        "reviews",
    ]
    .iter()
    .map(|member| export[*member].as_array().unwrap().len())
    .sum::<usize>();
    assert_eq!(items.len(), imported + source.len());
    assert!(
        items[..imported]
            .iter()
            .all(|event| event["action"] == "system.import"),
        "the system.import events are the newest"
    );
    // Newest first, so the imported history reads last, oldest event last.
    for (event, original) in items[imported..].iter().rev().zip(source.iter()) {
        for field in [
            "type",
            "action",
            "reason",
            "occurred_at",
            "resource_revision",
        ] {
            assert_eq!(event[field], original[field], "{field}");
        }
    }
}

#[tokio::test]
async fn a_replay_returns_the_same_result_and_a_changed_body_conflicts() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let before = project_count(&w).await;
    let key = uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
    let keyed = |body: Value| {
        w.owner(Method::POST, IMPORTS)
            .header("idempotency-key", &key)
            .json(body)
    };

    let (status, _, first) = keyed(export.clone()).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, _, again) = keyed(export.clone()).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(again, first);

    for field in ["/project/name", "/tasks/0/title"] {
        let mut changed = export.clone();
        *changed.pointer_mut(field).unwrap() = json!("Renamed");
        let (status, _, body) = keyed(changed).send(&w.app).await;
        assert_eq!(status, StatusCode::CONFLICT, "{field}: {body}");
        assert_eq!(body["code"], "idempotency_conflict", "{field}");
    }
    assert_eq!(project_count(&w).await, before + 1);
    assert!(staging_is_empty(&w));
}

#[tokio::test]
async fn only_the_owner_imports() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let before = project_count(&w).await;
    let agent = w.agent_token("importer").await;
    let (status, _, body) = w
        .req(Method::POST, IMPORTS)
        .bearer(&agent)
        .idempotency()
        .json(export.clone())
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "forbidden");
    let (status, _, body) = w
        .req(Method::POST, IMPORTS)
        .idempotency()
        .json(export)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(project_count(&w).await, before);
    assert!(staging_is_empty(&w));
}

#[tokio::test]
async fn a_cookie_import_needs_its_csrf_token() {
    let w = world().await;
    let (_, export) = seeded_export(&w).await;
    let (status, headers, login) = w
        .req(Method::POST, "/api/v1/session")
        .header("origin", ORIGIN)
        .json(json!({ "owner_token": w.owner_token }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{login}");
    let cookie = headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let csrf = login["csrf_token"].as_str().unwrap();
    let cookie_import = || {
        w.req(Method::POST, IMPORTS)
            .header("cookie", &cookie)
            .header("origin", ORIGIN)
            .idempotency()
            .json(export.clone())
    };

    let (status, _, body) = cookie_import().send(&w.app).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _, body) = cookie_import()
        .header("x-csrf-token", csrf)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn a_large_import_pages_its_id_map_and_budgets_each_record() {
    let w = world().await;
    let (_, mut export) = seeded_export(&w).await;
    let template = export["goals"][0].clone();
    let goals = export["goals"].as_array_mut().unwrap();
    for index in 0..600 {
        let mut goal = template.clone();
        goal["id"] = json!(uuid::Uuid::now_v7());
        goal["title"] = json!(format!("Goal {index}"));
        goal["description"] = json!("d".repeat(4_000));
        goals.push(goal);
    }
    assert!(
        export.to_string().len() > 2 * 1024 * 1024,
        "the whole body outgrows one record's budget"
    );

    let (status, _, result) = import(&w, export.clone()).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let map = id_map(&result);
    assert!(map.len() > 600, "spans several id map pages");
    assert_eq!(
        map.keys().cloned().collect::<BTreeSet<_>>(),
        record_ids(&export)
    );
}

#[tokio::test]
async fn the_contract_example_imports() {
    let w = world().await;
    let spec = load_spec();
    let example = spec["paths"]["/api/v1/imports"]["post"]["requestBody"]["content"]
        ["application/json"]["example"]
        .clone();
    let (status, _, result) = import(&w, example.clone()).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    assert_eq!(
        id_map(&result).keys().cloned().collect::<BTreeSet<_>>(),
        record_ids(&example)
    );
}

#[tokio::test]
async fn an_export_with_empty_client_fields_imports() {
    let w = world().await;
    let (_, export) = exported_with_session(&w, None).await;
    assert_eq!(export["sessions"][0]["client"], json!(""));
    assert_eq!(export["sessions"][0]["client_session_id"], json!(""));
    let (status, _, result) = import(&w, export).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
}

#[tokio::test]
async fn an_imported_session_keeps_its_client_fields() {
    let w = world().await;
    let (h, export) =
        exported_with_session(&w, Some(("vibe", "01994a00-0000-7000-8000-000000000001"))).await;
    let (status, _, result) = import(&w, export).send(&w.app).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let map = id_map(&result);
    let project = result["project_id"].as_str().unwrap();
    let task = &map[&h.task];
    let (status, _, sessions) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{project}/tasks/{task}/sessions"),
        )
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{sessions}");
    assert_eq!(sessions["items"][0]["client"], json!("vibe"));
    assert_eq!(
        sessions["items"][0]["client_session_id"],
        json!("01994a00-0000-7000-8000-000000000001")
    );
}
