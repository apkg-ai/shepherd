use super::*;
use crate::storage::testing::{store_options, test_clock};

async fn pragma_i64(pool: &SqlitePool, pragma: &'static str) -> i64 {
    sqlx::query_scalar(pragma).fetch_one(pool).await.unwrap()
}

fn dir_snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut entries: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(entry.path()).unwrap(),
            )
        })
        .collect();
    entries.sort();
    entries
}

async fn create_foreign_db(path: &Path, wal: bool) {
    let mut options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    if wal {
        options = options.journal_mode(SqliteJournalMode::Wal);
    }
    let mut conn = options.connect().await.unwrap();
    sqlx::raw_sql("CREATE TABLE legacy(x TEXT); INSERT INTO legacy VALUES('data');")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
}

// RUSTSEC-2026-0459: SQLite before 3.54.0 can leak page-cache memory
// through a crafted database/WAL pair.
#[tokio::test]
async fn bundled_sqlite_includes_the_page_cache_fix() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let version: String = sqlx::query_scalar("SELECT sqlite_version()")
        .fetch_one(store.pool())
        .await
        .unwrap();
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
    assert!(
        parts[..2] >= [3, 54][..],
        "bundled SQLite {version} predates 3.54.0"
    );
}

#[tokio::test]
async fn fresh_database_initializes_identity_and_sqlite_settings() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let pool = store.pool();

    assert_eq!(
        pragma_i64(pool, "PRAGMA application_id").await,
        APPLICATION_ID
    );
    assert_eq!(pragma_i64(pool, "PRAGMA foreign_keys").await, 1);
    assert_eq!(pragma_i64(pool, "PRAGMA synchronous").await, 2);
    assert_eq!(pragma_i64(pool, "PRAGMA busy_timeout").await, 5000);
    let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(journal, "wal");

    let meta = read_schema_meta(pool).await.unwrap();
    assert_eq!(meta.version, SCHEMA_VERSION);
    assert_eq!(meta.export_version, EXPORT_VERSION);
    let lock: i64 = sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(lock, 0);
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type='table' \
             AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND name != '_sqlx_migrations' \
             ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let expected = [
        "actors",
        "browser_sessions",
        "claims",
        "command_lock",
        "credentials",
        "document_revisions",
        "documents",
        "epic_dependencies",
        "epics",
        "events",
        "goals",
        "idempotency",
        "import_id_map",
        "projects",
        "reviews",
        "schema_meta",
        "security_audit",
        "sessions",
        "submissions",
        "task_dependencies",
        "task_types",
        "tasks",
    ];
    assert_eq!(tables, expected);
    let applied: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(applied, MIGRATIONS.len() as i64);
}

// A database created before the index migration existed upgrades in place:
// the locked baseline checksum still matches and only the new file applies.
#[tokio::test]
async fn index_migration_applies_over_an_existing_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let pool = build_pool(&dir.path().join("shepherd.db")).await.unwrap();
    Migrator::with_migrations(vec![migration(&MIGRATIONS[0])])
        .run(&pool)
        .await
        .unwrap();

    migrator().run(&pool).await.unwrap();
    let applied: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(applied, MIGRATIONS.len() as i64);
    for name in [
        "epics_project",
        "tasks_project_page",
        "documents_project_page",
        "submissions_task_page",
    ] {
        let index: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1")
                .bind(name)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert!(index.is_some(), "{name} must exist after upgrade");
    }
    pool.close().await;
}

#[tokio::test]
async fn fresh_database_header_carries_identity_before_close() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let probe = probe_header(&dir.path().join("shepherd.db")).unwrap();
    assert!(matches!(
        probe,
        HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID
    ));
    store.pool().close().await;
}

#[tokio::test]
async fn contended_checkpoint_fails_loudly_and_lands_when_readers_release() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("shepherd.db");
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let mut reader = SqliteConnectOptions::new()
        .filename(&db_path)
        .read_only(true)
        .connect()
        .await
        .unwrap();
    sqlx::query("BEGIN").execute(&mut reader).await.unwrap();
    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sqlite_master")
        .fetch_one(&mut reader)
        .await
        .unwrap();
    // value=value would be optimized to a no-op with no WAL frame.
    sqlx::query("UPDATE command_lock SET value=value+1 WHERE id=1")
        .execute(store.pool())
        .await
        .unwrap();

    // busy_timeout waits the full 5s before contention is reported.
    let err = checkpoint_identity(store.pool(), &db_path)
        .await
        .unwrap_err();
    assert!(matches!(err, StorageError::Checkpoint { .. }));

    sqlx::query("COMMIT").execute(&mut reader).await.unwrap();
    reader.close().await.unwrap();
    checkpoint_identity(store.pool(), &db_path).await.unwrap();
    store.pool().close().await;
}

#[tokio::test]
async fn fresh_open_rejects_a_file_that_appeared_mid_open() {
    // The race cannot be won deterministically; the guard is proven directly.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("late.db");
    create_foreign_db(&path, false).await;
    let pool = build_pool(&path).await.unwrap();
    let Err(err) = ensure_empty_schema(&pool, &path).await else {
        panic!("expected mid-open file rejection")
    };
    assert!(matches!(err, StorageError::ForeignDatabase { path: p } if p == path));
    pool.close().await;
}

#[tokio::test]
async fn empty_file_initializes_fresh_database() {
    let dir = tempfile::tempdir().unwrap();
    let options = store_options(dir.path(), "shepherd.db", test_clock());
    std::fs::write(&options.db_path, b"").unwrap();
    let store = open(options).await.unwrap();
    assert_eq!(
        pragma_i64(store.pool(), "PRAGMA application_id").await,
        APPLICATION_ID
    );
}

#[tokio::test]
async fn reopening_existing_database_preserves_state() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
            .await
            .unwrap();
        sqlx::query("UPDATE command_lock SET value=42 WHERE id=1")
            .execute(store.pool())
            .await
            .unwrap();
        store.pool().close().await;
    }
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let lock: i64 = sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(lock, 42);
}

#[tokio::test]
async fn crashed_v1_database_recovers_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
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

    let recovered = open(store_options(crash_dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let lock: i64 = sqlx::query_scalar("SELECT value FROM command_lock WHERE id=1")
        .fetch_one(recovered.pool())
        .await
        .unwrap();
    assert_eq!(lock, 7);
}

#[tokio::test]
async fn mvp_database_path_is_rejected_without_io() {
    let dir = tempfile::tempdir().unwrap();
    let mvp = dir.path().join("mvp").join("shepherd.db");
    let mut options = store_options(dir.path(), "ignored.db", test_clock());
    options.db_path = mvp.clone();
    options.mvp_db_path = Some(mvp.clone());
    let Err(err) = open(options).await else {
        panic!("expected MVP path rejection")
    };
    assert!(matches!(err, StorageError::MvpDatabase { path } if path == mvp));
    assert!(!mvp.exists());
}

#[tokio::test]
async fn mvp_database_indirect_path_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mvp_dir = dir.path().join("mvp");
    std::fs::create_dir_all(&mvp_dir).unwrap();
    let mvp = mvp_dir.join("shepherd.db");
    std::fs::write(&mvp, b"legacy bytes").unwrap();
    let indirect = dir
        .path()
        .join("mvp")
        .join("..")
        .join("mvp")
        .join("shepherd.db");
    let mut options = store_options(dir.path(), "ignored.db", test_clock());
    options.db_path = indirect;
    options.mvp_db_path = Some(mvp);
    let Err(err) = open(options).await else {
        panic!("expected MVP path rejection")
    };
    assert!(matches!(err, StorageError::MvpDatabase { .. }));
    assert_eq!(
        std::fs::read(dir.path().join("mvp").join("shepherd.db")).unwrap(),
        b"legacy bytes"
    );
}

async fn assert_rejected_without_byte_changes(dir: &Path, db_name: &str) {
    let options = store_options(dir, db_name, test_clock());
    let path = options.db_path.clone();
    let before = dir_snapshot(dir);
    let Err(err) = open(options).await else {
        panic!("expected foreign database rejection")
    };
    assert!(matches!(err, StorageError::ForeignDatabase { path: p } if p == path));
    assert_eq!(dir_snapshot(dir), before);
}

#[tokio::test]
async fn foreign_sqlite_database_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    create_foreign_db(&dir.path().join("legacy.db"), false).await;
    assert_rejected_without_byte_changes(dir.path(), "legacy.db").await;
}

#[tokio::test]
async fn foreign_wal_database_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    create_foreign_db(&dir.path().join("legacy.db"), true).await;
    assert_rejected_without_byte_changes(dir.path(), "legacy.db").await;
}

#[tokio::test]
async fn foreign_database_with_stray_wal_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    create_foreign_db(&dir.path().join("legacy.db"), false).await;
    std::fs::write(dir.path().join("legacy.db-wal"), b"stray wal bytes").unwrap();
    assert_rejected_without_byte_changes(dir.path(), "legacy.db").await;
}

#[tokio::test]
async fn non_sqlite_file_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.db"), b"not a database at all").unwrap();
    assert_rejected_without_byte_changes(dir.path(), "notes.db").await;
}

#[tokio::test]
async fn truncated_sqlite_header_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("stub.db"), SQLITE_MAGIC).unwrap();
    assert_rejected_without_byte_changes(dir.path(), "stub.db").await;
}

#[tokio::test]
async fn matching_id_without_schema_meta_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("claimed.db");
    create_foreign_db(&path, false).await;
    let mut conn = SqliteConnectOptions::new()
        .filename(&path)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA application_id=1397248068;")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    assert_rejected_without_byte_changes(dir.path(), "claimed.db").await;
}

#[tokio::test]
async fn matching_id_with_malformed_schema_meta_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("claimed.db");
    create_foreign_db(&path, false).await;
    let mut conn = SqliteConnectOptions::new()
        .filename(&path)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA application_id=1397248068; CREATE TABLE schema_meta(junk TEXT);")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    assert_rejected_without_byte_changes(dir.path(), "claimed.db").await;
}

#[tokio::test]
async fn matching_id_with_corrupt_schema_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corrupt.db");
    {
        let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
            .await
            .unwrap();
        store.pool().close().await;
        std::fs::copy(dir.path().join("shepherd.db"), &path).unwrap();
    }
    // Break sqlite_master's root page (offset 100), keeping the file header intact.
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[100] ^= 0xff;
    std::fs::write(&path, bytes).unwrap();

    // Only the data file is byte-compared: the read-only probe may leave -shm/-wal siblings.
    let before = std::fs::read(&path).unwrap();
    let Err(err) = open(store_options(dir.path(), "corrupt.db", test_clock())).await else {
        panic!("expected corrupt schema rejection")
    };
    assert!(matches!(err, StorageError::ForeignDatabase { .. }));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[tokio::test]
async fn remove_unless_landed_keeps_a_landed_database() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("shepherd.db");
    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    store.pool().close().await;
    remove_unless_landed(&db_path, file_identity(&db_path));
    assert!(db_path.exists());
}

#[tokio::test]
async fn remove_unless_landed_clears_an_unlanded_init_for_a_clean_retry() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("shepherd.db");
    {
        let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
            .await
            .unwrap();
        store.pool().close().await;
    }
    // Simulate a failed init: baseline applied, raw header still without the id.
    let mut bytes = std::fs::read(&db_path).unwrap();
    bytes[APPLICATION_ID_OFFSET..APPLICATION_ID_OFFSET + 4].fill(0);
    std::fs::write(&db_path, bytes).unwrap();
    std::fs::write(dir.path().join("shepherd.db-wal"), b"stray wal").unwrap();
    std::fs::write(dir.path().join("shepherd.db-shm"), b"stray shm").unwrap();

    remove_unless_landed(&db_path, file_identity(&db_path));
    assert!(!db_path.exists());
    assert!(!dir.path().join("shepherd.db-wal").exists());
    assert!(!dir.path().join("shepherd.db-shm").exists());

    let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap();
    let probe = probe_header(&db_path).unwrap();
    assert!(matches!(
        probe,
        HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID
    ));
    store.pool().close().await;
}

#[tokio::test]
async fn remove_unless_landed_spares_a_replacement_file() {
    // The race cannot be won deterministically; the guard is proven directly.
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("shepherd.db");
    {
        let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
            .await
            .unwrap();
        store.pool().close().await;
    }
    let created = file_identity(&db_path);
    assert!(created.is_some());

    // A foreign file swapped into the path after our init must survive cleanup.
    std::fs::write(dir.path().join("foreign.db"), b"foreign bytes").unwrap();
    let foreign_identity = file_identity(&dir.path().join("foreign.db")).unwrap();
    std::fs::rename(dir.path().join("foreign.db"), &db_path).unwrap();
    std::fs::write(dir.path().join("shepherd.db-wal"), b"stray wal").unwrap();
    std::fs::write(dir.path().join("shepherd.db-shm"), b"stray shm").unwrap();

    remove_unless_landed(&db_path, created);
    assert_eq!(file_identity(&db_path), Some(foreign_identity));
    assert_eq!(std::fs::read(&db_path).unwrap(), b"foreign bytes".to_vec());
    assert_eq!(
        std::fs::read(dir.path().join("shepherd.db-wal")).unwrap(),
        b"stray wal".to_vec()
    );
    assert_eq!(
        std::fs::read(dir.path().join("shepherd.db-shm")).unwrap(),
        b"stray shm".to_vec()
    );

    // The spared foreign file is then rejected by the next open, not absorbed.
    let Err(err) = open(store_options(dir.path(), "shepherd.db", test_clock())).await else {
        panic!("expected foreign database rejection")
    };
    assert!(matches!(err, StorageError::ForeignDatabase { .. }));
}

#[tokio::test]
async fn remove_unless_landed_spares_files_it_never_proved_owning() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("shepherd.db");
    std::fs::write(dir.path().join("shepherd.db-wal"), b"stray wal").unwrap();

    // An unlanded db without a captured identity is not provably ours.
    std::fs::write(&db_path, SQLITE_MAGIC).unwrap();
    remove_unless_landed(&db_path, None);
    assert!(db_path.exists());
    assert!(dir.path().join("shepherd.db-wal").exists());

    // The db missing from the path: surviving sidecars are not provably ours either.
    let identity = file_identity(&db_path).unwrap();
    std::fs::remove_file(&db_path).unwrap();
    remove_unless_landed(&db_path, Some(identity));
    assert!(dir.path().join("shepherd.db-wal").exists());
}

#[tokio::test]
async fn contended_fresh_init_is_cleaned_up_and_retryable() {
    // The reader must snapshot after the WAL conversion (earlier would block
    // build_pool) but before the baseline commit, so it cannot be scheduled
    // deterministically; retry the whole first-open until it truly contends.
    for _ in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("shepherd.db");
        let wal_path = dir.path().join("shepherd.db-wal");
        let reader = tokio::spawn({
            let (db_path, wal_path) = (db_path.clone(), wal_path.clone());
            async move {
                while !wal_path.exists() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                let mut conn = SqliteConnectOptions::new()
                    .filename(&db_path)
                    .read_only(true)
                    .connect()
                    .await
                    .unwrap();
                sqlx::query("BEGIN").execute(&mut conn).await.unwrap();
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sqlite_master")
                    .fetch_one(&mut conn)
                    .await
                    .unwrap();
                // Hold the snapshot far beyond the checkpoint's busy_timeout.
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });

        match open(store_options(dir.path(), "shepherd.db", test_clock())).await {
            Err(StorageError::Checkpoint { .. }) => {
                reader.abort();
                assert!(!db_path.exists());
                assert!(!wal_path.exists());
                assert!(!dir.path().join("shepherd.db-shm").exists());

                let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
                    .await
                    .unwrap();
                let probe = probe_header(&db_path).unwrap();
                assert!(matches!(
                    probe,
                    HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID
                ));
                store.pool().close().await;
                return;
            }
            Ok(store) => {
                store.pool().close().await;
                reader.abort();
            }
            Err(other) => panic!("unexpected open error: {other:?}"),
        }
    }
    panic!("could not trigger checkpoint contention in 5 attempts");
}

#[tokio::test]
async fn newer_schema_meta_is_rejected_without_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
            .await
            .unwrap();
        store.pool().close().await;
    }
    let mut conn = SqliteConnectOptions::new()
        .filename(dir.path().join("shepherd.db"))
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("UPDATE schema_meta SET version=2, export_version='3.0.0';")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();

    let db_path = dir.path().join("shepherd.db");
    let before = std::fs::read(&db_path).unwrap();
    let Err(err) = open(store_options(dir.path(), "shepherd.db", test_clock())).await else {
        panic!("expected schema mismatch rejection")
    };
    assert!(matches!(
        err,
        StorageError::SchemaMismatch { version: 2, export_version } if export_version == "3.0.0"
    ));
    // Only the data file is byte-compared: the read-only probe may leave -shm/-wal siblings.
    assert_eq!(std::fs::read(&db_path).unwrap(), before);
}

#[tokio::test]
async fn unknown_future_migration_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = open(store_options(dir.path(), "shepherd.db", test_clock()))
            .await
            .unwrap();
        store.pool().close().await;
    }
    let mut conn = SqliteConnectOptions::new()
        .filename(dir.path().join("shepherd.db"))
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO _sqlx_migrations \
             (version, description, installed_on, success, checksum, execution_time) \
             VALUES (99990101000001, 'future', CURRENT_TIMESTAMP, TRUE, x'00', 0);",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();

    let Err(err) = open(store_options(dir.path(), "shepherd.db", test_clock())).await else {
        panic!("expected future migration rejection")
    };
    assert!(matches!(err, StorageError::Migrate(_)));
}

// A key that cannot open the stored replies is refused before migrations
// write anything: the database stays as its own release left it.
#[tokio::test]
async fn a_mismatched_replay_key_is_refused_before_any_migration() {
    use crate::model::ActorId;
    use crate::storage::{IdempotencyAad, TestCodec, TestKeyProvider};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shepherd.db");
    let pool = build_pool(&path).await.unwrap();
    Migrator::with_migrations(vec![migration(&MIGRATIONS[0])])
        .run(&pool)
        .await
        .unwrap();
    let actor = ActorId::generate(chrono::Utc::now());
    let key = uuid::Uuid::now_v7();
    let sealed = TestCodec::new(Arc::new(TestKeyProvider([3; 32])))
        .seal(
            &IdempotencyAad {
                actor_id: &actor,
                key: &key,
                request_hash: "hash",
            },
            b"{}",
        )
        .unwrap();
    sqlx::query(
        "INSERT INTO actors (id, kind, label, revoked, created_at) \
         VALUES (?1, 'human', 'owner', 0, 'x')",
    )
    .bind(actor.to_string())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO idempotency (actor_id, key, command_id, request_hash, response_status, \
         response_ciphertext, nonce, created_at, expires_at) \
         VALUES (?1, ?2, 'c', 'hash', 201, ?3, ?4, 'x', 'y')",
    )
    .bind(actor.to_string())
    .bind(key.to_string())
    .bind(sealed.ciphertext)
    .bind(sealed.nonce)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let foreign = StoreOptions {
        codec: Arc::new(TestCodec::new(Arc::new(TestKeyProvider([9; 32])))),
        ..store_options(dir.path(), "shepherd.db", test_clock())
    };
    let refused = open(foreign).await;
    assert!(
        matches!(&refused, Err(StorageError::Integrity(reason)) if reason.contains("replay key")),
        "{:?}",
        refused.err()
    );
    let pool = build_pool(&path).await.unwrap();
    assert_eq!(
        pragma_i64(&pool, "SELECT count(*) FROM _sqlx_migrations").await,
        1,
        "no migration ran"
    );
    pool.close().await;
}
