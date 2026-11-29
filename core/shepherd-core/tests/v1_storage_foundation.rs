use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use shepherd_core::model::{Actor, ActorId, ActorKind, Clock, CommandId, TestClock};
use shepherd_core::storage::rows::{
    IdempotencyRecord, get_actor, get_idempotency, insert_actor, put_idempotency,
};
use shepherd_core::storage::{
    APPLICATION_ID, EXPORT_VERSION, IdempotencyAad, SCHEMA_VERSION, SealedResponse, StorageError,
    Store, StoreOptions, open, testing,
};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqliteConnection};
use uuid::Uuid;

fn start_time() -> DateTime<Utc> {
    "2026-09-14T00:00:00Z".parse().unwrap()
}

fn options(dir: &tempfile::TempDir, db_name: &str, clock: Arc<TestClock>) -> StoreOptions {
    testing::store_options(dir.path(), db_name, clock)
}

async fn open_store(dir: &tempfile::TempDir, clock: Arc<TestClock>) -> Store {
    open(options(dir, "shepherd.db", clock)).await.unwrap()
}

// Persisted-state assertions go through an independent read-only connection.
async fn independent_connection(path: &Path) -> SqliteConnection {
    SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await
        .unwrap()
}

fn actor(now: DateTime<Utc>, label: &str) -> Actor {
    Actor {
        id: ActorId::generate(now),
        kind: ActorKind::Agent,
        label: label.to_string(),
        revoked: false,
        created_at: now,
    }
}

#[tokio::test]
async fn fresh_database_opens_with_v1_identity() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock).await;
    let db_path = dir.path().join("shepherd.db");

    let mut conn = independent_connection(&db_path).await;
    let application_id: i64 = sqlx::query_scalar("PRAGMA application_id")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(application_id, APPLICATION_ID);
    let (version, export_version): (i64, String) =
        sqlx::query_as("SELECT version, export_version FROM schema_meta")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(export_version, EXPORT_VERSION);
    let lock_value: i64 = sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(lock_value, 0);
    let baseline_applied: i64 =
        sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE version=20260914000001")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(baseline_applied, 1);
    conn.close().await.unwrap();
    drop(store);
}

#[tokio::test]
async fn reopening_v1_database_preserves_data_without_new_migrations() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let registered = actor(clock.now(), "kept-agent");
    {
        let store = open_store(&dir, clock.clone()).await;
        let inserted = registered.clone();
        store
            .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &inserted).await }))
            .await
            .unwrap();
        store.pool().close().await;
    }
    let store = open_store(&dir, clock).await;
    assert_eq!(
        get_actor(store.pool(), &registered.id).await.unwrap(),
        Some(registered)
    );
    let migrations: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(store.pool())
        .await
        .unwrap();
    // Every shipped migration applied once; a reopen adds nothing.
    let shipped = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations"))
        .unwrap()
        .count();
    assert_eq!(migrations, shipped as i64);
}

async fn assert_rejection_leaves_bytes_untouched(dir: &tempfile::TempDir, db_name: &str) {
    let clock = Arc::new(TestClock::new(start_time()));
    let opts = options(dir, db_name, clock);
    let path = opts.db_path.clone();
    let before = std::fs::read(&path).unwrap();

    let Err(err) = open(opts).await else {
        panic!("expected rejection of {db_name}");
    };
    assert!(matches!(err, StorageError::ForeignDatabase { path: p } if p == path));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let entries: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec![db_name.to_string()]);
}

#[tokio::test]
async fn foreign_nonempty_database_is_rejected_without_modified_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.db");
    let mut conn = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE mvp_tasks(id TEXT); INSERT INTO mvp_tasks VALUES('t-1');")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    assert_rejection_leaves_bytes_untouched(&dir, "legacy.db").await;
}

#[tokio::test]
async fn non_sqlite_file_is_rejected_without_modified_bytes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.db"), b"plain text, not a database").unwrap();
    assert_rejection_leaves_bytes_untouched(&dir, "notes.db").await;
}

#[tokio::test]
async fn foreign_wal_database_is_rejected_without_modified_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.db");
    let mut conn = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE mvp_tasks(id TEXT); INSERT INTO mvp_tasks VALUES('t-1');")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    assert_rejection_leaves_bytes_untouched(&dir, "legacy.db").await;
}

#[tokio::test]
async fn crashed_v1_database_recovers_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock.clone()).await;
    sqlx::query("UPDATE command_lock SET value=7 WHERE id=1")
        .execute(store.pool())
        .await
        .unwrap();

    // Crash simulation: db + hot WAL survive without the -shm index.
    let crash_dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        dir.path().join("shepherd.db"),
        crash_dir.path().join("shepherd.db"),
    )
    .unwrap();
    std::fs::copy(
        dir.path().join("shepherd.db-wal"),
        crash_dir.path().join("shepherd.db-wal"),
    )
    .unwrap();
    store.pool().close().await;

    let recovered = open_store(&crash_dir, clock).await;
    let lock: i64 = sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
        .fetch_one(recovered.pool())
        .await
        .unwrap();
    assert_eq!(lock, 7);
}

#[tokio::test]
async fn newer_schema_database_is_rejected_without_data_changes() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    {
        let store = open_store(&dir, clock.clone()).await;
        store.pool().close().await;
    }
    let db_path = dir.path().join("shepherd.db");
    let mut conn = SqliteConnectOptions::new()
        .filename(&db_path)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("UPDATE schema_meta SET version=2, export_version='3.0.0';")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();

    let before = std::fs::read(&db_path).unwrap();
    let Err(err) = open(options(&dir, "shepherd.db", clock)).await else {
        panic!("expected schema mismatch rejection");
    };
    assert!(matches!(
        err,
        StorageError::SchemaMismatch { version: 2, export_version } if export_version == "3.0.0"
    ));
    assert_eq!(std::fs::read(&db_path).unwrap(), before);
}

#[tokio::test]
async fn mvp_database_path_is_rejected_without_open() {
    let dir = tempfile::tempdir().unwrap();
    let mvp: PathBuf = dir
        .path()
        .join("mvp-home")
        .join(".shepherd")
        .join("shepherd.db");
    let clock = Arc::new(TestClock::new(start_time()));
    let mut opts = options(&dir, "ignored.db", clock);
    opts.db_path = mvp.clone();
    opts.mvp_db_path = Some(mvp.clone());
    let Err(err) = open(opts).await else {
        panic!("expected MVP rejection");
    };
    assert!(matches!(err, StorageError::MvpDatabase { path } if path == mvp));
    assert!(!mvp.exists());
}

#[tokio::test]
async fn failure_injected_after_insert_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock.clone()).await;
    let db_path = dir.path().join("shepherd.db");

    let prior = actor(clock.now(), "prior");
    let prior_insert = prior.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &prior_insert).await }))
        .await
        .unwrap();

    let failing = actor(clock.now(), "failing");
    let failing_insert = failing.clone();
    let now = clock.now();
    let Err(err) = store
        .command_transaction(|tx| {
            Box::pin(async move {
                insert_actor(tx, &failing_insert).await?;
                put_idempotency(
                    tx,
                    &IdempotencyRecord {
                        actor_id: failing_insert.id,
                        key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
                        command_id: CommandId::generate(now),
                        request_hash: "hash-rollback".to_string(),
                        response_status: 201,
                        sealed: SealedResponse {
                            ciphertext: vec![1],
                            nonce: vec![0; 12],
                        },
                        created_at: now,
                        expires_at: now + TimeDelta::days(7),
                    },
                )
                .await?;
                Err::<(), _>(StorageError::Corrupt("injected failure".into()))
            })
        })
        .await
    else {
        panic!("expected injected failure");
    };
    assert!(matches!(err, StorageError::Corrupt(_)));

    let mut conn = independent_connection(&db_path).await;
    let actors: Vec<String> = sqlx::query_scalar("SELECT label FROM actors WHERE id != ?1")
        .bind(ActorId::SYSTEM.to_string())
        .fetch_all(&mut conn)
        .await
        .unwrap();
    assert_eq!(actors, vec!["prior".to_string()]);
    let idempotency_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(idempotency_rows, 0);
    conn.close().await.unwrap();
}

#[tokio::test]
async fn two_file_backed_pools_serialize_commands() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    // The second open also exercises the identity probe against a live WAL database.
    let store_a = Arc::new(open_store(&dir, clock.clone()).await);
    let store_b = Arc::new(open_store(&dir, clock).await);

    let in_flight = Arc::new(AtomicI64::new(0));
    let max_in_flight = Arc::new(AtomicI64::new(0));
    let mut handles = Vec::new();
    for store in [store_a.clone(), store_b.clone()] {
        for _ in 0..12 {
            let store = store.clone();
            let in_flight = in_flight.clone();
            let max_in_flight = max_in_flight.clone();
            handles.push(tokio::spawn(async move {
                store
                    .command_transaction(|tx| {
                        Box::pin(async move {
                            let concurrent = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                            max_in_flight.fetch_max(concurrent, Ordering::SeqCst);
                            let value: i64 =
                                sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
                                    .fetch_one(&mut **tx)
                                    .await?;
                            // Widen the read-modify-write window so lost updates would surface.
                            tokio::time::sleep(Duration::from_millis(2)).await;
                            sqlx::query("UPDATE command_lock SET value=?1 WHERE id=1")
                                .bind(value + 1)
                                .execute(&mut **tx)
                                .await?;
                            in_flight.fetch_sub(1, Ordering::SeqCst);
                            Ok(())
                        })
                    })
                    .await
            }));
        }
    }
    for handle in handles {
        handle.await.unwrap().unwrap();
    }

    assert_eq!(max_in_flight.load(Ordering::SeqCst), 1);
    let final_value: i64 = sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
        .fetch_one(store_a.pool())
        .await
        .unwrap();
    assert_eq!(final_value, 24);
}

#[tokio::test]
async fn idempotency_codec_round_trips_and_rejects_tampered_aad() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock.clone()).await;

    let agent = actor(clock.now(), "sealer");
    let mut conn = store.pool().acquire().await.unwrap();
    insert_actor(&mut conn, &agent).await.unwrap();
    let key = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let aad = IdempotencyAad {
        actor_id: &agent.id,
        key: &key,
        request_hash: "hash-seal",
    };
    let sealed = store.codec().seal(&aad, b"claim grant body").unwrap();
    assert_ne!(sealed.ciphertext, b"claim grant body");

    let now = clock.now();
    put_idempotency(
        &mut conn,
        &IdempotencyRecord {
            actor_id: agent.id,
            key,
            command_id: CommandId::generate(now),
            request_hash: "hash-seal".to_string(),
            response_status: 201,
            sealed,
            created_at: now,
            expires_at: now + TimeDelta::days(7),
        },
    )
    .await
    .unwrap();

    let stored = get_idempotency(store.pool(), &agent.id, &key, clock.now())
        .await
        .unwrap()
        .expect("stored replay row");
    assert_eq!(
        store.codec().open(&aad, &stored.sealed).unwrap(),
        b"claim grant body"
    );

    let wrong_aad = IdempotencyAad {
        actor_id: &agent.id,
        key: &key,
        request_hash: "hash-other",
    };
    assert!(matches!(
        store.codec().open(&wrong_aad, &stored.sealed),
        Err(StorageError::Codec(_))
    ));
}

#[tokio::test]
async fn idempotency_lookup_honors_ttl_with_test_clock() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock.clone()).await;

    let agent = actor(clock.now(), "replayer");
    let mut conn = store.pool().acquire().await.unwrap();
    insert_actor(&mut conn, &agent).await.unwrap();
    let key = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let now = clock.now();
    put_idempotency(
        &mut conn,
        &IdempotencyRecord {
            actor_id: agent.id,
            key,
            command_id: CommandId::generate(now),
            request_hash: "hash-ttl".to_string(),
            response_status: 200,
            sealed: SealedResponse {
                ciphertext: vec![5],
                nonce: vec![0; 12],
            },
            created_at: now,
            expires_at: now + TimeDelta::days(7),
        },
    )
    .await
    .unwrap();

    clock.advance(TimeDelta::days(7) - TimeDelta::milliseconds(1));
    assert!(
        get_idempotency(store.pool(), &agent.id, &key, clock.now())
            .await
            .unwrap()
            .is_some()
    );
    clock.advance(TimeDelta::milliseconds(1));
    assert!(
        get_idempotency(store.pool(), &agent.id, &key, clock.now())
            .await
            .unwrap()
            .is_none()
    );
}

// Structural equivalence: applying every migration in order must produce
// exactly the objects the contract schema declares (applied migrations are
// checksum-locked, so additions land as new files rather than baseline edits).
#[tokio::test]
async fn applied_migrations_match_contract_schema() {
    async fn schema_objects(sources: Vec<String>) -> Vec<(String, String, String)> {
        let mut conn = SqliteConnectOptions::new()
            .in_memory(true)
            .connect()
            .await
            .unwrap();
        for source in sources {
            // Trusted repo files; raw_sql requires an owned SqlSafeStr.
            sqlx::raw_sql(sqlx::AssertSqlSafe(source))
                .execute(&mut conn)
                .await
                .unwrap();
        }
        let objects = sqlx::query_as::<_, (String, String, String)>(
            "SELECT type, name, COALESCE(sql, '') FROM sqlite_master \
             WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
        )
        .fetch_all(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        objects
    }

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths: Vec<PathBuf> = std::fs::read_dir(manifest.join("migrations"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    let migrations: Vec<String> = paths
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    assert!(!migrations.is_empty());
    let contract =
        vec![std::fs::read_to_string(manifest.join("../../plan/contracts/schema.sql")).unwrap()];

    let migrated = schema_objects(migrations).await;
    let declared = schema_objects(contract).await;
    assert!(!migrated.is_empty());
    assert_eq!(migrated, declared);
}

// The default task page must walk the page index in order instead of
// collecting the project's tasks and sorting each page in a temp B-tree.
#[tokio::test]
async fn default_task_page_uses_the_page_index_without_a_temp_sort() {
    use sqlx::Row as _;

    let dir = tempfile::tempdir().unwrap();
    let store = open_store(&dir, Arc::new(TestClock::new(start_time()))).await;
    let rows = sqlx::query(
        "EXPLAIN QUERY PLAN SELECT id FROM tasks \
         WHERE project_id = 'p' AND archived = 0 \
         ORDER BY created_at ASC, id ASC LIMIT 51",
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    let plan: Vec<String> = rows
        .iter()
        .map(|row| row.try_get::<String, _>("detail").unwrap())
        .collect();
    let joined = plan.join(" | ");
    assert!(
        joined.contains("tasks_project_page"),
        "the default page query must use the page index, got: {joined}"
    );
    assert!(
        !joined.to_ascii_lowercase().contains("temp b-tree"),
        "the default page query must not sort in a temp B-tree, got: {joined}"
    );
}

#[tokio::test]
async fn reopening_a_database_with_a_dangling_reference_fails_the_integrity_check() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock.clone()).await;
    store.pool().close().await;

    // An offline edit with enforcement off, as the sqlite3 shell defaults to.
    let mut conn = SqliteConnectOptions::new()
        .filename(dir.path().join("shepherd.db"))
        .foreign_keys(false)
        .connect()
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('g1', 1, 'x', 'x', 'missing-project', 'g', '', 0)",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();

    let err = open(options(&dir, "shepherd.db", clock))
        .await
        .err()
        .unwrap();
    let message = err.to_string();
    assert!(
        matches!(err, StorageError::Integrity(_))
            && message.contains("goals")
            && message.contains("projects"),
        "expected a foreign key report naming goals and projects, got: {message}"
    );
}

#[tokio::test]
async fn writes_prune_expired_replay_records_in_bounded_batches() {
    use shepherd_core::storage::rows::IDEMPOTENCY_PRUNE_BATCH;

    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(TestClock::new(start_time()));
    let store = open_store(&dir, clock.clone()).await;
    let actor = testing::seed_actor(&store, ActorKind::Agent, "agent").await;
    let now = clock.now();
    let record =
        |key: Uuid, created_at: DateTime<Utc>, expires_at: DateTime<Utc>| IdempotencyRecord {
            actor_id: actor.id,
            key,
            command_id: CommandId::generate(now),
            request_hash: "hash".into(),
            response_status: 200,
            sealed: SealedResponse {
                ciphertext: vec![1],
                nonce: vec![0; 12],
            },
            created_at,
            expires_at,
        };
    let new_key = || Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let long_ago = now - TimeDelta::days(8);

    let mut conn = store.pool().acquire().await.unwrap();
    for _ in 0..70 {
        let stale = record(new_key(), long_ago, now - TimeDelta::days(1));
        put_idempotency(&mut conn, &stale).await.unwrap();
    }
    let live_key = new_key();
    put_idempotency(
        &mut conn,
        &record(live_key, long_ago, now + TimeDelta::days(1)),
    )
    .await
    .unwrap();
    let expired = async |conn: &mut sqlx::pool::PoolConnection<sqlx::Sqlite>| -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM idempotency WHERE expires_at <= ?1")
            .bind(shepherd_core::storage::rows::format_ts(&now))
            .fetch_one(&mut **conn)
            .await
            .unwrap()
    };
    assert_eq!(expired(&mut conn).await, 70);

    let fresh = || record(new_key(), now, now + TimeDelta::days(7));
    put_idempotency(&mut conn, &fresh()).await.unwrap();
    assert_eq!(expired(&mut conn).await, 70 - IDEMPOTENCY_PRUNE_BATCH);
    put_idempotency(&mut conn, &fresh()).await.unwrap();
    assert_eq!(expired(&mut conn).await, 0);
    assert!(
        get_idempotency(&mut *conn, &actor.id, &live_key, now)
            .await
            .unwrap()
            .is_some(),
        "unexpired records survive pruning"
    );
}
