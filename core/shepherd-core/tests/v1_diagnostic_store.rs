use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use shepherd_core::commands::CommandContext;
use shepherd_core::error::DomainError;
use shepherd_core::model::{Actor, ActorKind, CommandId, ProjectCreate, TestClock};
use shepherd_core::queries::ListParams;
use shepherd_core::storage::{
    StorageError, Store, StoreOptions, UnavailableCodec, open, open_diagnostic, testing,
};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqliteConnection};
use uuid::Uuid;

fn options(dir: &Path, clock: Arc<TestClock>) -> StoreOptions {
    testing::store_options(dir, "shepherd.db", clock)
}

fn ctx(actor: &Actor, now: DateTime<Utc>) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(now),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: None,
    }
}

async fn create_project(store: &Store, owner: &Actor, name: &str) {
    store
        .create_project(
            ctx(owner, store.clock().now()),
            ProjectCreate {
                name: name.to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
}

/// A closed v1 database holding one owner and the named projects.
async fn seeded(dir: &Path, clock: Arc<TestClock>, projects: &[&str]) -> Actor {
    let store = open(options(dir, clock)).await.unwrap();
    let owner = testing::seed_actor(&store, ActorKind::Human, "owner").await;
    for name in projects {
        create_project(&store, &owner, name).await;
    }
    store.pool().close().await;
    owner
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

async fn add_dangling_goal(db: &Path) {
    let mut conn = offline(db).await;
    sqlx::query(
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('g1', 1, 'x', 'x', 'missing-project', 'g', '', 0)",
    )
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

async fn project_names(store: &Store) -> Vec<String> {
    store
        .list_projects(&ListParams::default())
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|project| project.name)
        .collect()
}

#[tokio::test]
async fn a_database_that_fails_its_checks_still_opens_for_reading() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    let db = dir.path().join("shepherd.db");
    seeded(dir.path(), clock.clone(), &["Intact"]).await;
    add_dangling_goal(&db).await;

    let refused = open(options(dir.path(), clock.clone()))
        .await
        .err()
        .unwrap();
    assert!(matches!(refused, StorageError::Integrity(_)), "{refused}");

    let store = open_diagnostic(options(dir.path(), clock)).await.unwrap();
    assert_eq!(project_names(&store).await, ["Intact"]);
}

#[tokio::test]
async fn the_diagnostic_store_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    let db = dir.path().join("shepherd.db");
    let owner = seeded(dir.path(), clock.clone(), &["Intact"]).await;
    // An install one migration behind: diagnostic mode must not bring it forward.
    let mut conn = offline(&db).await;
    sqlx::raw_sql(
        "DROP TABLE import_id_map; \
         DELETE FROM _sqlx_migrations WHERE version = (SELECT max(version) FROM _sqlx_migrations);",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();
    let staged = dir.path().join("staging").join("import-crashed.db");
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, b"left by a crashed import").unwrap();
    let before = contents(&db).await;

    let store = open_diagnostic(options(dir.path(), clock)).await.unwrap();
    let write = store
        .create_project(
            ctx(&owner, store.clock().now()),
            ProjectCreate {
                name: "Refused".into(),
                ..Default::default()
            },
        )
        .await;
    assert!(write.is_err(), "a read-only store accepted a write");
    assert_eq!(project_names(&store).await, ["Intact"]);
    store.pool().close().await;

    assert_eq!(contents(&db).await, before);
    assert!(staged.exists(), "the diagnostic open swept staging");
}

#[tokio::test]
async fn a_missing_key_still_reads_but_opens_no_seal() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    seeded(dir.path(), clock.clone(), &["Intact"]).await;

    let mut opts = options(dir.path(), clock);
    opts.codec = Arc::new(UnavailableCodec);
    let store = open_diagnostic(opts).await.unwrap();
    assert_eq!(project_names(&store).await, ["Intact"]);
    let sealed = store.codec().seal_bytes(b"aad", b"plaintext");
    assert!(matches!(sealed, Err(StorageError::Codec(_))));
}

#[tokio::test]
async fn the_diagnostic_open_refuses_what_open_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();

    let missing = open_diagnostic(options(dir.path(), clock.clone())).await;
    assert!(matches!(missing, Err(StorageError::Io(_))));
    assert!(!dir.path().join("shepherd.db").exists());

    let mvp: PathBuf = dir.path().join("mvp").join("shepherd.db");
    let mut opts = options(dir.path(), clock.clone());
    opts.db_path = mvp.clone();
    let refused = open_diagnostic(opts).await;
    assert!(matches!(refused, Err(StorageError::MvpDatabase { .. })));

    let foreign = dir.path().join("notes.db");
    std::fs::write(&foreign, b"plain text, not a database").unwrap();
    let mut opts = options(dir.path(), clock.clone());
    opts.db_path = foreign.clone();
    let refused = open_diagnostic(opts).await;
    assert!(matches!(refused, Err(StorageError::ForeignDatabase { .. })));
    assert_eq!(
        std::fs::read(&foreign).unwrap(),
        b"plain text, not a database"
    );

    let db = dir.path().join("shepherd.db");
    seeded(dir.path(), clock.clone(), &[]).await;
    let mut conn = offline(&db).await;
    sqlx::raw_sql("UPDATE schema_meta SET version = 2, export_version = '3.0.0';")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    let before = std::fs::read(&db).unwrap();
    let refused = open_diagnostic(options(dir.path(), clock)).await;
    assert!(matches!(
        refused,
        Err(StorageError::SchemaMismatch { version: 2, .. })
    ));
    assert_eq!(std::fs::read(&db).unwrap(), before);
}

#[tokio::test]
async fn a_damaged_page_reads_as_an_integrity_failure() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    let db = dir.path().join("shepherd.db");
    let store = open(options(dir.path(), clock.clone())).await.unwrap();
    for n in 0..400 {
        testing::seed_actor(
            &store,
            ActorKind::Agent,
            &format!("agent {n:04} {}", "x".repeat(64)),
        )
        .await;
    }
    store.pool().close().await;

    let mut conn = offline(&db).await;
    let page_size: i64 = sqlx::query_scalar("PRAGMA page_size")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    let leaf: i64 = sqlx::query_scalar(
        "SELECT pageno FROM dbstat WHERE name = 'actors' AND pagetype = 'leaf' \
         ORDER BY pageno LIMIT 1",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();
    let mut bytes = std::fs::read(&db).unwrap();
    let start = usize::try_from((leaf - 1) * page_size).unwrap();
    let page_type = start + if leaf == 1 { 100 } else { 0 };
    bytes[page_type] = 0xff;
    std::fs::write(&db, bytes).unwrap();

    let store = open_diagnostic(options(dir.path(), clock)).await.unwrap();
    let read = sqlx::query_scalar::<_, String>("SELECT label FROM actors")
        .fetch_all(store.pool())
        .await
        .map_err(DomainError::from)
        .expect_err("a damaged page must not read cleanly");
    assert_eq!(read.code(), "integrity_failure", "{read:?}");
}
