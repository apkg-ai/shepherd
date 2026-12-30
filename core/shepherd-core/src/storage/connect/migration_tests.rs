use super::*;
use crate::commands::CommandContext;
use crate::model::{ActorKind, CommandId, EventType, ProjectCreate};
use crate::queries::ListParams;
use crate::storage::testing::{seed_actor, store_options, test_clock};

#[test]
fn every_migration_file_is_registered() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut on_disk: Vec<i64> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.split('_').next().unwrap().parse().unwrap()
        })
        .collect();
    on_disk.sort_unstable();
    let registered: Vec<i64> = MIGRATIONS.iter().map(|(version, _, _)| *version).collect();
    assert_eq!(registered, on_disk);
}

// Upgrade path through the production open: a database whose immutable
// events predate the revision floor is repaired on the next start.
#[tokio::test]
async fn open_repairs_legacy_immutable_event_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = seed_actor(&store, ActorKind::Human, "owner").await;
    let now = store.clock().now();
    let project = store
        .create_project(
            CommandContext {
                actor: owner.clone(),
                command_id: CommandId::generate(now),
                idempotency_key: uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
                request_hash: Some("legacy-fixture".into()),
                expected_revision: None,
            },
            ProjectCreate {
                name: "P".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    for event_type in ["session.recorded", "review.recorded"] {
        sqlx::query(
            "INSERT INTO events (action, reason, project_id, actor_id, command_id, type, \
                 resource_id, resource_revision, occurred_at, affected_ids) \
                 VALUES ('legacy', '', ?1, ?2, ?3, ?4, ?5, 0, '2026-09-14T00:00:00.000Z', '[]')",
        )
        .bind(project.to_string())
        .bind(owner.id.to_string())
        .bind(CommandId::generate(now).to_string())
        .bind(event_type)
        .bind(uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
        .execute(store.pool())
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 20261025000001")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;

    let store = open(store_options(dir.path(), "shepherd.db", clock))
        .await
        .unwrap();
    let history = store
        .list_history(&project, None, &ListParams::default())
        .await
        .unwrap();
    let immutable: Vec<i64> = history
        .items
        .iter()
        .filter(|event| {
            matches!(
                event.event_type,
                EventType::SessionRecorded | EventType::ReviewRecorded
            )
        })
        .map(|event| event.resource_revision)
        .collect();
    assert_eq!(immutable, vec![1, 1]);
}

// One project, task type, task, claim and session, written before any column addition.
async fn seed_session_chain(pool: &sqlx::SqlitePool) {
    for statement in [
        "INSERT INTO actors (id, kind, label, revoked, created_at) \
         VALUES ('a1', 'human', 'owner', 0, '2026-09-14T09:00:00.000Z')",
        "INSERT INTO projects (id, revision, created_at, updated_at, name, description, \
         settings, archived) VALUES ('p1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'P', '', '{\"proposal_gate\":true,\"planning_required\":false,\
         \"plan_review\":\"human\",\"work_review\":\"human\"}', 0)",
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('g1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'G', '', 0)",
        "INSERT INTO epics (id, revision, created_at, updated_at, project_id, goal_id, title, \
         description, status, archived) VALUES ('e1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'g1', 'E', '', 'open', 0)",
        "INSERT INTO task_types (id, revision, created_at, updated_at, project_id, key, label, \
         archived, builtin) VALUES ('tt1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'code', 'Code', 0, 1)",
        "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, epic_id, title, \
         description, type_key, status, phase, planning_required, plan_review, work_review, \
         archived, attempt_count) VALUES ('t1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'e1', 'T', '', 'code', 'active', 'execution', 0, \
         'human', 'human', 0, 0)",
        "INSERT INTO claims (id, project_id, task_id, actor_id, phase, acquired_at, expires_at, \
         status, task_revision, lease_hash) VALUES ('c1', 'p1', 't1', 'a1', 'execute', \
         '2026-09-14T09:00:00.000Z', '2026-09-14T09:05:00.000Z', 'active', 1, 'hash')",
        "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, started_at, ended_at, \
         outcome, summary, failure_reason, document_revision_ids, links) VALUES ('s1', 't1', \
         'c1', 'a1', 'execute', '2026-09-14T09:00:00.000Z', '2026-09-14T09:00:00.000Z', \
         'succeeded', 'done', '', '[]', '[]')",
    ] {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

#[tokio::test]
async fn added_columns_backfill_existing_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shepherd.db");
    let pool = build_pool(&path).await.unwrap();
    // Every migration before the first column addition.
    Migrator::with_migrations(
        MIGRATIONS
            .iter()
            .filter(|(version, ..)| *version < 20_261_226_000_001)
            .map(migration)
            .collect(),
    )
    .run(&pool)
    .await
    .unwrap();
    seed_session_chain(&pool).await;
    pool.close().await;

    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let flag: i64 =
        sqlx::query_scalar("SELECT requires_pull_request FROM task_types WHERE id = 'tt1'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(flag, 0);
    let session: (String, String, String) = sqlx::query_as(
        "SELECT pull_request_url, client, client_session_id FROM sessions WHERE id = 's1'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(session, (String::new(), String::new(), String::new()));
    let lease_seconds: i64 = sqlx::query_scalar("SELECT lease_seconds FROM claims WHERE id = 'c1'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(lease_seconds, 300);
    let learnings: String = sqlx::query_scalar("SELECT learnings FROM sessions WHERE id = 's1'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(learnings, "");
    // The migrated settings carry memory and still load as ProjectSettings.
    let settings_json: String = sqlx::query_scalar("SELECT settings FROM projects WHERE id = 'p1'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    let settings: crate::model::ProjectSettings = serde_json::from_str(&settings_json).unwrap();
    assert!(settings.memory);
}

// The project_memory upgrade: documents and their revisions survive the
// rebuild with the same ids, the deferred FK pair still checks clean, and
// every project ends up with exactly one built-in runs-last memory type.
#[tokio::test]
async fn project_memory_preserves_documents_and_seeds_the_builtin_type() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shepherd.db");
    let pool = build_pool(&path).await.unwrap();
    Migrator::with_migrations(
        MIGRATIONS
            .iter()
            .filter(|(version, ..)| *version < 20_261_230_000_001)
            .map(migration)
            .collect(),
    )
    .run(&pool)
    .await
    .unwrap();
    for statement in [
        "INSERT INTO actors (id, kind, label, revoked, created_at) \
         VALUES ('a1', 'human', 'owner', 0, '2026-09-14T09:00:00.000Z')",
        "INSERT INTO projects (id, revision, created_at, updated_at, name, description, \
         settings, archived) VALUES ('p1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'P', '', '{\"proposal_gate\":true,\"planning_required\":false,\
         \"plan_review\":\"human\",\"work_review\":\"human\",\"memory\":true}', 0)",
        "INSERT INTO projects (id, revision, created_at, updated_at, name, description, \
         settings, archived) VALUES ('p2', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'P2', '', '{\"proposal_gate\":true,\"planning_required\":false,\
         \"plan_review\":\"human\",\"work_review\":\"human\",\"memory\":true}', 0)",
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('g1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'G', '', 0)",
        "INSERT INTO epics (id, revision, created_at, updated_at, project_id, goal_id, title, \
         description, status, archived) VALUES ('e1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'g1', 'E', '', 'open', 0)",
        "INSERT INTO task_types (id, revision, created_at, updated_at, project_id, key, label, \
         archived, builtin, requires_pull_request) VALUES ('tt1', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p1', 'code', 'Code', 0, 1, 0)",
        // A custom memory type in p2 keeps its label and flags but becomes the built-in.
        "INSERT INTO task_types (id, revision, created_at, updated_at, project_id, key, label, \
         archived, builtin, requires_pull_request) VALUES ('tt2', 1, '2026-09-14T09:00:00.000Z', \
         '2026-09-14T09:00:00.000Z', 'p2', 'memory', 'Custom', 1, 0, 1)",
        "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, epic_id, title, \
         description, type_key, status, phase, planning_required, plan_review, work_review, \
         archived, attempt_count) VALUES ('t1', 1, \
         '2026-09-14T09:00:00.000Z', '2026-09-14T09:00:00.000Z', 'p1', 'e1', 'T', '', 'code', \
         'active', 'execution', 0, 'human', 'human', 0, 0)",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    // The cyclic deferred FK pair (documents.latest_revision_id <->
    // document_revisions.document_id) and the task's plan link commit in one
    // transaction.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO documents (id, revision, created_at, updated_at, project_id, \
         owner_kind, owner_id, kind, title, latest_revision_id) VALUES ('d1', 1, \
         '2026-09-14T09:00:00.000Z', '2026-09-14T09:00:00.000Z', 'p1', 'project', 'p1', \
         'brief', 'Brief', 'r1')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO document_revisions (id, document_id, number, body, links, actor_id, \
         created_at) VALUES ('r1', 'd1', 1, 'body', '[]', 'a1', '2026-09-14T09:00:00.000Z')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE tasks SET selected_plan_revision_id = 'r1' WHERE id = 't1'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    pool.close().await;

    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let document: (String, String, String) =
        sqlx::query_as("SELECT id, kind, latest_revision_id FROM documents WHERE id = 'd1'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(document, ("d1".into(), "brief".into(), "r1".into()));
    let revision: (String, String, i64) =
        sqlx::query_as("SELECT id, document_id, number FROM document_revisions WHERE id = 'r1'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(revision, ("r1".into(), "d1".into(), 1));
    let selected: Option<String> =
        sqlx::query_scalar("SELECT selected_plan_revision_id FROM tasks WHERE id = 't1'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(selected.as_deref(), Some("r1"));
    let dangling: Vec<(String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(store.pool())
        .await
        .unwrap();
    assert!(dangling.is_empty(), "{dangling:?}");

    // p1 gained the built-in; p2's custom type became it, keeping its flags.
    let builtin: (String, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT id, builtin, runs_last, archived, requires_pull_request FROM task_types \
         WHERE project_id = 'p1' AND key = 'memory'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!((builtin.1, builtin.2, builtin.3, builtin.4), (1, 1, 0, 0));
    uuid::Uuid::parse_str(&builtin.0).unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM task_types WHERE project_id = 'p1' AND key = 'memory'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(count, 1);
    let custom: (String, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT id, builtin, runs_last, archived, requires_pull_request FROM task_types \
         WHERE project_id = 'p2' AND key = 'memory'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(custom.0, "tt2");
    assert_eq!((custom.1, custom.2, custom.3, custom.4), (1, 1, 1, 1));
    let label: String = sqlx::query_scalar(
        "SELECT label FROM task_types WHERE project_id = 'p2' AND key = 'memory'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(label, "Custom");

    // The one-per-project index and the ownership CHECK backstop the command rules.
    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO documents (id, revision, created_at, updated_at, project_id, \
         owner_kind, owner_id, kind, title, latest_revision_id) VALUES ('d2', 1, 'x', 'x', \
         'p1', 'project', 'p1', 'memory', 'M', 'r2')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO document_revisions (id, document_id, number, body, links, actor_id, \
         created_at) VALUES ('r2', 'd2', 1, 'b', '[]', 'a1', 'x')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (id, owner_kind, owner_id) in [
        ("d3", "project", "p1"),
        ("d4", "epic", "e1"),
        ("d5", "project", "p2"),
    ] {
        let err = sqlx::query(
            "INSERT INTO documents (id, revision, created_at, updated_at, project_id, \
             owner_kind, owner_id, kind, title, latest_revision_id) VALUES (?1, 1, 'x', 'x', \
             'p1', ?2, ?3, 'memory', 'M', 'r9')",
        )
        .bind(id)
        .bind(owner_kind)
        .bind(owner_id)
        .execute(store.pool())
        .await
        .unwrap_err();
        assert!(err.to_string().contains("constraint"), "{id}: {err}");
    }
}
