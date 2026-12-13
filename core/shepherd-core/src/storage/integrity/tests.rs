use std::sync::Arc;

use sqlx::pool::PoolConnection;
use sqlx::{Sqlite, SqliteConnection};
use uuid::Uuid;

use super::*;
use crate::model::ActorKind;
use crate::storage::testing::{seed_actor, store_options, test_clock};
use crate::storage::{IdempotencyAad, IdempotencyCodec, Store, TestCodec, TestKeyProvider, open};

async fn store(dir: &tempfile::TempDir) -> Store {
    open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap()
}

// Damage goes in through a connection that no longer enforces foreign keys.
async fn unchecked(store: &Store) -> PoolConnection<Sqlite> {
    let mut conn = store.pool().acquire().await.unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await
        .unwrap();
    conn
}

async fn run(conn: &mut SqliteConnection, sql: &'static str) {
    sqlx::raw_sql(sql).execute(conn).await.unwrap();
}

#[tokio::test]
async fn a_healthy_database_has_no_issues() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut conn = store.pool().acquire().await.unwrap();
    assert_eq!(inspect(&mut conn, PageCheck::Full).await.unwrap(), vec![]);
}

#[tokio::test]
async fn a_dangling_reference_names_the_row_by_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut conn = unchecked(&store).await;
    run(
        &mut conn,
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('goal-7', 1, 'x', 'x', 'gone', 'g', '', 0)",
    )
    .await;
    let issues = inspect(&mut conn, PageCheck::Full).await.unwrap();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].check, "foreign_key");
    assert_eq!(issues[0].table.as_deref(), Some("goals"));
    assert_eq!(issues[0].id.as_deref(), Some("goal-7"));
    assert_eq!(
        issues[0].render(),
        "foreign key: goals goal-7 project_id references a missing projects row"
    );
}

#[tokio::test]
async fn a_dependency_cycle_names_a_dependency_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut conn = unchecked(&store).await;
    run(
        &mut conn,
        "INSERT INTO task_dependencies (id, revision, project_id, dependent_id, \
         prerequisite_id, created_at, updated_at) VALUES \
         ('dep-a', 1, 'p', 'task-1', 'task-2', 'x', 'x'), \
         ('dep-b', 1, 'p', 'task-2', 'task-1', 'x', 'x')",
    )
    .await;
    let issues = inspect(&mut conn, PageCheck::Quick).await.unwrap();
    let cycle = issues
        .iter()
        .find(|issue| issue.check == "dependency_cycle")
        .expect("the cycle is found");
    assert_eq!(cycle.table.as_deref(), Some("task_dependencies"));
    assert!(
        matches!(cycle.id.as_deref(), Some("dep-a" | "dep-b")),
        "{cycle:?}"
    );
}

#[tokio::test]
async fn missing_serialization_and_schema_rows_are_issues() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut conn = unchecked(&store).await;
    run(&mut conn, "DELETE FROM command_lock").await;
    run(&mut conn, "INSERT INTO schema_meta VALUES (1, '2.0.0')").await;
    let checks: Vec<&str> = inspect(&mut conn, PageCheck::Quick)
        .await
        .unwrap()
        .iter()
        .map(|issue| issue.check)
        .collect();
    assert_eq!(checks, ["command_lock", "schema_meta"]);
}

#[test]
fn a_summary_names_the_first_issues_and_points_at_doctor() {
    let issue = |n: usize| IntegrityIssue {
        check: "foreign_key",
        table: Some("tasks".into()),
        id: Some(format!("t{n}")),
        detail: "references a missing epics row".into(),
        action: RESTORE,
    };
    let few: Vec<IntegrityIssue> = (0..2).map(issue).collect();
    assert_eq!(
        summarize(&few),
        "2 integrity issue(s): foreign key: tasks t0 references a missing epics row; \
         foreign key: tasks t1 references a missing epics row"
    );
    let many: Vec<IntegrityIssue> = (0..7).map(issue).collect();
    let summary = summarize(&many);
    assert!(summary.starts_with("7 integrity issue(s)"), "{summary}");
    assert!(
        summary.contains("t4") && !summary.contains("t5"),
        "{summary}"
    );
    assert!(summary.ends_with("run `shepherd-server doctor` for the rest"));
}

fn codec(key: u8) -> TestCodec {
    TestCodec::new(Arc::new(TestKeyProvider([key; 32])))
}

async fn store_sealed_reply(store: &Store, codec: &dyn IdempotencyCodec) {
    let actor = seed_actor(store, ActorKind::Human, "owner").await;
    let key = Uuid::now_v7();
    let sealed = codec
        .seal(
            &IdempotencyAad {
                actor_id: &actor.id,
                key: &key,
                request_hash: "hash",
            },
            b"{}",
        )
        .unwrap();
    sqlx::query(
        "INSERT INTO idempotency (actor_id, key, command_id, request_hash, response_status, \
         response_ciphertext, nonce, created_at, expires_at) \
         VALUES (?1, ?2, 'c', 'hash', 201, ?3, ?4, 'x', 'y')",
    )
    .bind(actor.id.to_string())
    .bind(key.to_string())
    .bind(sealed.ciphertext)
    .bind(sealed.nonce)
    .execute(store.pool())
    .await
    .unwrap();
}

#[tokio::test]
async fn the_replay_key_must_open_the_newest_stored_reply() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut conn = store.pool().acquire().await.unwrap();
    // Nothing sealed yet: any key is acceptable.
    assert_eq!(replay_key_issue(&mut conn, &codec(9)).await.unwrap(), None);

    store_sealed_reply(&store, &codec(3)).await;
    assert_eq!(replay_key_issue(&mut conn, &codec(3)).await.unwrap(), None);
    let issue = replay_key_issue(&mut conn, &codec(9))
        .await
        .unwrap()
        .expect("a foreign key cannot open the reply");
    assert_eq!(issue.check, "replay_key");
}

// A dropped table leaves page and foreign-key checks clean: startup must
// still refuse it as damage, not fail later on "no such table".
#[tokio::test]
async fn a_missing_table_is_a_finding_and_fails_the_startup_check() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut conn = unchecked(&store).await;
    run(&mut conn, "DROP TABLE command_lock").await;

    let issues = inspect(&mut conn, PageCheck::Quick).await.unwrap();
    let rendered: Vec<String> = issues.iter().map(IntegrityIssue::render).collect();
    assert_eq!(
        rendered,
        ["missing table: command_lock is absent; every v1 database has it"]
    );
    let Err(StorageError::Integrity(reason)) = check_database(&mut conn, PageCheck::Quick).await
    else {
        panic!("a missing table fails the startup check");
    };
    assert!(reason.contains("missing table: command_lock"), "{reason}");
}

#[tokio::test]
async fn a_malformed_stored_reply_is_not_blamed_on_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let actor = seed_actor(&store, ActorKind::Human, "owner").await;
    sqlx::query(
        "INSERT INTO idempotency (actor_id, key, command_id, request_hash, response_status, \
         response_ciphertext, nonce, created_at, expires_at) \
         VALUES (?1, 'not-a-uuid', 'c', 'hash', 201, x'00', x'00', 'x', 'y')",
    )
    .bind(actor.id.to_string())
    .execute(store.pool())
    .await
    .unwrap();

    let mut conn = store.pool().acquire().await.unwrap();
    let issue = replay_key_issue(&mut conn, &codec(3))
        .await
        .unwrap()
        .expect("the damaged row is reported");
    assert_eq!(
        (issue.check, issue.table.as_deref(), issue.action),
        ("stored_reply", Some("idempotency"), RESTORE)
    );
    assert!(issue.id.unwrap().starts_with("rowid "));
}
