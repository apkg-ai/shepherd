// Diagnostic-only mode (plan/13): authenticated reads and export are served,
// every write answers 503 integrity_failure, and the database is never written.
mod common;
mod daemon;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use common::{World, capture_logs, load_spec, seed_hierarchy, world};
use daemon::{http, private_dir, spawn_daemon, ui_dir};
use serde_json::{Value, json};
use shepherd_core::storage::{open_diagnostic, testing};
use shepherd_server::{AppState, AuthConfig};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqliteConnection};

const ORIGIN: &str = "http://127.0.0.1:7437";
const OPERATION_IDS: &str = include_str!("../../../scripts/v1-operation-ids.txt");

// ── Helpers ─────────────────────────────────────────────────────────────

fn uuid() -> String {
    uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string()
}

// An offline edit with enforcement off, as the sqlite3 shell defaults to.
async fn offline(db: &Path) -> SqliteConnection {
    SqliteConnectOptions::new()
        .filename(db)
        .foreign_keys(false)
        .connect()
        .await
        .unwrap()
}

async fn edit(db: &Path, sql: &str) {
    let mut conn = offline(db).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
}

async fn contents(db: &Path) -> Vec<(String, Vec<String>)> {
    let mut conn = SqliteConnectOptions::new()
        .filename(db)
        .read_only(true)
        .connect()
        .await
        .unwrap();
    let contents = testing::table_contents(&mut conn).await;
    conn.close().await.unwrap();
    contents
}

const DANGLING_GOAL: &str = "INSERT INTO goals (id, revision, created_at, updated_at, \
     project_id, title, description, archived) \
     VALUES ('g1', 1, 'x', 'x', 'missing-project', 'g', '', 0)";

fn damaged_goal(project: &str) -> String {
    format!(
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('{}', 1, 'not-a-time', 'not-a-time', '{project}', \
         'damaged', '', 0)",
        uuid()
    )
}

/// The world's data directory served again in diagnostic mode, as `serve`
/// does when the startup checks fail.
async fn diagnostic(w: &World, reason: &str) -> axum::Router {
    let store = open_diagnostic(testing::store_options(
        w._dir.path(),
        "shepherd.db",
        w.clock.clone(),
    ))
    .await
    .unwrap();
    let state = AppState::diagnostic(
        reason.to_string(),
        Some(Arc::new(store)),
        AuthConfig::new(7437, false),
    );
    shepherd_server::router(state, "does-not-exist")
}

fn is_refusal(status: StatusCode, body: &Value) -> bool {
    status == StatusCode::SERVICE_UNAVAILABLE && body["code"] == "integrity_failure"
}

// ── Raw HTTP against the built daemon ───────────────────────────────────

fn owner_head(data_dir: &Path, request_line: &str) -> String {
    let token = std::fs::read_to_string(data_dir.join("owner-token")).unwrap();
    format!(
        "{request_line}\r\nAuthorization: Bearer {}\r\n",
        token.trim()
    )
}

fn body_of(response: &str) -> Value {
    serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
}

fn post(addr: &str, data_dir: &Path, path: &str, body: &Value) -> String {
    let head = format!(
        "{}Idempotency-Key: {}\r\nContent-Type: application/json\r\n",
        owner_head(data_dir, &format!("POST {path} HTTP/1.1")),
        uuid()
    );
    http(addr, &head, &body.to_string())
}

fn created(addr: &str, data_dir: &Path, path: &str, body: Value) -> String {
    let response = post(addr, data_dir, path, &body);
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    body_of(&response)["id"].as_str().unwrap().to_string()
}

fn get(addr: &str, data_dir: &Path, path: &str) -> String {
    http(
        addr,
        &owner_head(data_dir, &format!("GET {path} HTTP/1.1")),
        "",
    )
}

/// Health fails, an anonymous caller learns nothing, the owner reads, and a
/// write is refused naming `reason`.
fn assert_diagnostic(addr: &str, data_dir: &Path, project: &str, reason: &str) {
    let health = http(addr, "GET /health HTTP/1.1\r\n", "");
    assert!(
        health.starts_with("HTTP/1.1 503") && health.contains("integrity_failure"),
        "{health}"
    );
    let anonymous = http(addr, "GET /api/v1/principal HTTP/1.1\r\n", "");
    assert!(anonymous.starts_with("HTTP/1.1 401"), "{anonymous}");
    assert!(!anonymous.contains(reason), "{anonymous}");
    let principal = get(addr, data_dir, "/api/v1/principal");
    assert!(principal.starts_with("HTTP/1.1 200"), "{principal}");
    let projects = get(addr, data_dir, "/api/v1/projects");
    assert!(projects.starts_with("HTTP/1.1 200"), "{projects}");
    assert!(projects.contains(project), "{projects}");
    let refused = post(
        addr,
        data_dir,
        "/api/v1/projects",
        &json!({ "name": "New" }),
    );
    assert!(refused.starts_with("HTTP/1.1 503"), "{refused}");
    assert!(
        refused.contains("integrity_failure") && refused.contains(reason),
        "{refused}"
    );
}

#[test]
fn missing_replay_key_enters_diagnostic_only_mode() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    created(
        &daemon.addr,
        data_dir.path(),
        "/api/v1/projects",
        json!({ "name": "Intact" }),
    );
    drop(daemon);
    std::fs::remove_file(data_dir.path().join("replay-key")).unwrap();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    assert_diagnostic(&daemon.addr, data_dir.path(), "Intact", "replay key");
    // Never silently regenerate the replay key (plan/12).
    assert!(!data_dir.path().join("replay-key").exists());
}

#[tokio::test]
async fn a_dangling_reference_boots_into_diagnostic_mode() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let project = created(
        &daemon.addr,
        data_dir.path(),
        "/api/v1/projects",
        json!({ "name": "Intact" }),
    );
    drop(daemon);
    edit(&data_dir.path().join("shepherd.db"), DANGLING_GOAL).await;

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    assert_diagnostic(
        &daemon.addr,
        data_dir.path(),
        "Intact",
        "foreign key: goals g1",
    );
    let export = get(
        &daemon.addr,
        data_dir.path(),
        &format!("/api/v1/projects/{project}/export"),
    );
    assert!(export.starts_with("HTTP/1.1 200"), "{export}");
}

// plan/12: a replay key from another install cannot open the stored replies,
// so the daemon refuses to write with it instead of failing every replay.
#[test]
fn a_mismatched_replay_key_enters_diagnostic_only_mode() {
    use std::os::unix::fs::PermissionsExt;

    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    created(
        &daemon.addr,
        data_dir.path(),
        "/api/v1/projects",
        json!({ "name": "Intact" }),
    );
    drop(daemon);

    let key_path = data_dir.path().join("replay-key");
    let foreign = [0x5a_u8; 32];
    std::fs::write(&key_path, foreign).unwrap();
    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600)).unwrap();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    assert_diagnostic(&daemon.addr, data_dir.path(), "Intact", "replay key");
    assert_eq!(
        std::fs::read(&key_path).unwrap(),
        foreign,
        "never regenerated"
    );
}

#[tokio::test]
async fn a_diagnostic_session_writes_nothing() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let dir = data_dir.path();
    let daemon = spawn_daemon(dir, ui_dist.path(), fake_home.path(), &[]);
    let addr = daemon.addr.clone();
    let project = created(&addr, dir, "/api/v1/projects", json!({ "name": "Intact" }));
    let goal = created(
        &addr,
        dir,
        &format!("/api/v1/projects/{project}/goals"),
        json!({ "title": "G" }),
    );
    let epic = created(
        &addr,
        dir,
        &format!("/api/v1/projects/{project}/epics"),
        json!({ "goal_id": goal, "title": "E" }),
    );
    let task = created(
        &addr,
        dir,
        &format!("/api/v1/projects/{project}/tasks"),
        json!({ "epic_id": epic, "title": "T", "type_key": "code" }),
    );
    drop(daemon);

    let db = dir.join("shepherd.db");
    // A lease long past its expiry: a running sweeper would close it at once.
    let claim = uuid();
    edit(
        &db,
        &format!(
            "{DANGLING_GOAL}; INSERT INTO claims (id, task_id, actor_id, phase, acquired_at, \
             expires_at, status, task_revision, lease_hash, project_id) \
             SELECT '{claim}', '{task}', actor_id, 'execute', '2026-01-01T00:00:00.000Z', \
             '2026-01-01T00:05:00.000Z', 'active', 1, 'hash', '{project}' \
             FROM credentials LIMIT 1"
        ),
    )
    .await;
    let staged = dir.join("staging").join("import-crashed.db");
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, b"left by a crashed import").unwrap();
    let before = contents(&db).await;

    let daemon = spawn_daemon(dir, ui_dist.path(), fake_home.path(), &[]);
    let addr = daemon.addr.clone();
    assert_diagnostic(&addr, dir, "Intact", "foreign key: goals g1");
    for path in [
        format!("/api/v1/projects/{project}/tasks/{task}"),
        format!("/api/v1/projects/{project}/claims"),
        format!("/api/v1/projects/{project}/export"),
    ] {
        let read = get(&addr, dir, &path);
        assert!(read.starts_with("HTTP/1.1 200"), "{path}: {read}");
    }
    let token = std::fs::read_to_string(dir.join("owner-token")).unwrap();
    let login = http(
        &addr,
        &format!(
            "POST /api/v1/session HTTP/1.1\r\nOrigin: http://{addr}\r\nContent-Type: application/json\r\n"
        ),
        &json!({ "owner_token": token.trim() }).to_string(),
    );
    assert!(login.starts_with("HTTP/1.1 503"), "{login}");
    let refused = post(
        &addr,
        dir,
        &format!("/api/v1/projects/{project}/goals"),
        &json!({ "title": "G2" }),
    );
    assert!(refused.starts_with("HTTP/1.1 503"), "{refused}");
    drop(daemon);

    assert_eq!(contents(&db).await, before);
    assert!(staged.exists(), "diagnostic mode swept staging");
}

// ── In-process: the contract, sessions and damaged rows ─────────────────

#[tokio::test]
async fn every_mutation_in_the_contract_is_refused() {
    let w = world().await;
    let app = diagnostic(&w, "dangling reference").await;
    let spec = load_spec();
    let mut walked = BTreeSet::new();
    let (mut reads, mut writes) = (0, 0);
    for (template, item) in spec["paths"].as_object().unwrap() {
        let path = template
            .split('/')
            .map(|segment| {
                if segment.starts_with('{') {
                    uuid()
                } else {
                    segment.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        for (verb, operation) in item.as_object().unwrap() {
            let Ok(method) = verb.to_uppercase().parse::<Method>() else {
                continue;
            };
            let id = operation["operationId"].as_str().unwrap();
            walked.insert(id.to_string());
            let (status, _, body) = w.owner(method.clone(), &path).send(&app).await;
            if id == "getHealth" {
                assert!(is_refusal(status, &body), "{id}: {status} {body}");
            } else if method == Method::GET {
                reads += 1;
                assert!(!is_refusal(status, &body), "{id} was refused: {body}");
            } else {
                writes += 1;
                assert!(is_refusal(status, &body), "{id}: {status} {body}");
                assert_eq!(body["detail"], "dangling reference", "{id}");
            }
        }
    }
    let contract: BTreeSet<String> = OPERATION_IDS.lines().map(str::to_string).collect();
    assert_eq!(walked, contract);
    assert_eq!((reads, writes), (29, 40));
}

#[tokio::test]
async fn login_is_refused_and_an_existing_session_still_reads() {
    let w = world().await;
    let (status, headers, body) = w
        .req(Method::POST, "/api/v1/session")
        .header("origin", ORIGIN)
        .json(json!({ "owner_token": w.owner_token }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    let app = diagnostic(&w, "dangling reference").await;

    let (status, _, body) = w
        .req(Method::POST, "/api/v1/session")
        .header("origin", ORIGIN)
        .json(json!({ "owner_token": w.owner_token }))
        .send(&app)
        .await;
    assert!(is_refusal(status, &body), "{status} {body}");

    let (status, _, body) = w
        .req(Method::GET, "/api/v1/projects")
        .header("cookie", &cookie)
        .send(&app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for (method, path) in [
        (Method::POST, "/api/v1/projects"),
        (Method::DELETE, "/api/v1/session"),
    ] {
        let (status, _, body) = w
            .req(method, path)
            .header("cookie", &cookie)
            .header("origin", ORIGIN)
            .header("X-CSRF-Token", &csrf)
            .json(json!({ "name": "P" }))
            .send(&app)
            .await;
        assert!(is_refusal(status, &body), "{path}: {status} {body}");
    }
    // The refusal names the reason before the CSRF and Origin checks can answer 403.
    for origin in [None, Some(ORIGIN)] {
        let mut request = w
            .req(Method::POST, "/api/v1/projects")
            .header("cookie", &cookie);
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let (status, _, body) = request.json(json!({ "name": "P" })).send(&app).await;
        assert!(is_refusal(status, &body), "{origin:?}: {status} {body}");
        assert_eq!(body["detail"], "dangling reference");
    }
}

#[tokio::test]
async fn health_says_whether_reads_are_served() {
    let w = world().await;
    let with_store = diagnostic(&w, "dangling reference").await;
    let without = shepherd_server::router(
        AppState::diagnostic("unreadable".into(), None, AuthConfig::new(7437, false)),
        "does-not-exist",
    );
    for (app, says) in [
        (with_store, "reads and project export work"),
        (without, "every API call is refused"),
    ] {
        let (status, _, body) = w.req(Method::GET, "/health").send(&app).await;
        assert!(is_refusal(status, &body), "{status} {body}");
        let detail = body["detail"].as_str().unwrap();
        assert!(detail.contains(says), "{detail}");
    }
}

#[tokio::test]
async fn export_refuses_a_damaged_project_and_serves_an_intact_one() {
    let w = world().await;
    let damaged = seed_hierarchy(&w).await;
    let intact = seed_hierarchy(&w).await;
    edit(
        &w._dir.path().join("shepherd.db"),
        &damaged_goal(&damaged.project),
    )
    .await;
    let app = diagnostic(&w, "dangling reference").await;

    let (status, _, body) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/export", damaged.project),
        )
        .send(&app)
        .await;
    assert!(is_refusal(status, &body), "{status} {body}");

    let (status, bytes) = w
        .owner(
            Method::GET,
            &format!("/api/v1/projects/{}/export", intact.project),
        )
        .send_raw(&app)
        .await;
    assert_eq!(status, StatusCode::OK);
    let export: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(export["version"], "2.0.0");
    assert_eq!(export["project"]["id"], intact.project.as_str());
    assert_eq!(export["tasks"][0]["id"], intact.task.as_str());
}

#[tokio::test]
async fn a_read_over_a_damaged_row_is_integrity_failure() {
    let (capture, _guard) = capture_logs();
    let w = world().await;
    let damaged = seed_hierarchy(&w).await;
    let intact = seed_hierarchy(&w).await;
    edit(
        &w._dir.path().join("shepherd.db"),
        &damaged_goal(&damaged.project),
    )
    .await;
    let app = diagnostic(&w, "dangling reference").await;
    // A parallel test that logged first without a subscriber cached the
    // gate's callsite as disabled.
    tracing::callsite::rebuild_interest_cache();

    let goals = |project: &str| format!("/api/v1/projects/{project}/goals");
    let (status, _, body) = w
        .owner(Method::GET, &goals(&damaged.project))
        .send(&app)
        .await;
    assert!(is_refusal(status, &body), "{status} {body}");
    let (status, _, body) = w
        .owner(Method::GET, &goals(&intact.project))
        .send(&app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines = capture.lines();
    let logged = lines
        .iter()
        .find(|line| line["code"] == "integrity_failure")
        .unwrap_or_else(|| panic!("the damaged read is logged: {lines:#?}"));
    assert!(logged["cause"].is_string(), "{logged}");
}

#[tokio::test]
async fn a_cycle_damaged_graph_is_read_without_hanging() {
    let w = world().await;
    let h = seed_hierarchy(&w).await;
    let (status, _, second) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/tasks", h.project),
        )
        .idempotency()
        .json(json!({ "epic_id": h.epic, "title": "T2", "type_key": "code" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second = second["id"].as_str().unwrap();
    let (status, _, body) = w
        .owner(
            Method::POST,
            &format!("/api/v1/projects/{}/dependencies", h.project),
        )
        .idempotency()
        .json(json!({ "level": "task", "dependent_id": second, "prerequisite_id": h.task }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    edit(
        &w._dir.path().join("shepherd.db"),
        &format!(
            "INSERT INTO task_dependencies (id, revision, project_id, dependent_id, \
             prerequisite_id, created_at, updated_at) SELECT '{}', 1, project_id, \
             prerequisite_id, dependent_id, created_at, updated_at FROM task_dependencies",
            uuid()
        ),
    )
    .await;
    let app = diagnostic(&w, "dependency cycle").await;

    let project = &h.project;
    for path in [
        format!("/api/v1/projects/{project}/epics/{}/graph", h.epic),
        format!("/api/v1/projects/{project}/goals/{}/graph", h.goal),
        format!("/api/v1/projects/{project}/work?phase=execute"),
        format!("/api/v1/projects/{project}/tasks/{}", h.task),
        format!("/api/v1/projects/{project}/export"),
    ] {
        let read = w.owner(Method::GET, &path).send_raw(&app);
        let (status, _) = tokio::time::timeout(Duration::from_secs(5), read)
            .await
            .unwrap_or_else(|_| panic!("{path} hung over a dependency cycle"));
        assert!(
            status == StatusCode::OK || status == StatusCode::SERVICE_UNAVAILABLE,
            "{path}: {status}"
        );
    }
}
