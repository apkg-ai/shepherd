use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::*;
use crate::commands::CommandContext;
use crate::model::{Clock, CommandId, ProjectCreate};
use crate::storage::testing::test_clock;
use crate::storage::{AesGcmCodec, FileReplayKeyProvider, StoreOptions, migrator, open};

/// A stopped daemon's data directory: provisioned key, owner token, and one
/// sealed reply for the key check to open.
struct Install {
    _root: tempfile::TempDir,
    data: PathBuf,
}

async fn install() -> Install {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    let paths = IdentityPaths::new(&data);
    let provider = FileReplayKeyProvider::provision(&paths.replay_key()).unwrap();
    let store = open(StoreOptions {
        db_path: data.join(DB_FILE),
        mvp_db_path: Some(root.path().join("mvp").join("shepherd.db")),
        clock: test_clock(),
        codec: Arc::new(AesGcmCodec::new(Arc::new(provider))),
    })
    .await
    .unwrap();
    let owner = store.ensure_owner(&paths).await.unwrap().actor;
    let now = store.clock().now();
    let ctx = CommandContext {
        actor: owner,
        command_id: CommandId::generate(now),
        idempotency_key: uuid::Uuid::now_v7(),
        request_hash: Some("create".into()),
        expected_revision: None,
    };
    let project = ProjectCreate {
        name: "P".into(),
        description: None,
        settings: None,
    };
    store.create_project(ctx, project).await.unwrap();
    store.close().await;
    Install { _root: root, data }
}

async fn run(data: &Path) -> DoctorReport {
    doctor(data, test_clock().now()).await.unwrap()
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn checks(report: &DoctorReport) -> Vec<&'static str> {
    report.issues.iter().map(|issue| issue.check).collect()
}

#[tokio::test]
async fn a_healthy_install_passes_and_is_left_as_it_was() {
    let install = install().await;
    let db = install.data.join(DB_FILE);
    let before = fs::read(&db).unwrap();
    let mut files = entries(&install.data);

    let report = run(&install.data).await;
    assert!(report.passed(), "{:?}", report.issues);
    assert_eq!(report.status, "pass");
    let schema = report.schema.as_ref().unwrap();
    assert_eq!(schema.application_id, crate::storage::APPLICATION_ID);
    assert!(schema.migrations_pending.is_empty());
    assert_eq!(schema.migrations_applied, schema.migrations_known);
    assert!(report.storage.as_ref().unwrap().page_count > 0);
    assert_eq!(report.expired_claims.as_ref().unwrap().count, 0);

    assert_eq!(fs::read(&db).unwrap(), before, "doctor never writes");
    files.push(LOCK_FILE.into());
    files.sort();
    assert_eq!(entries(&install.data), files, "only the lock file is added");
}

#[tokio::test]
async fn a_dangling_reference_is_reported_by_resource_id_with_an_action() {
    let install = install().await;
    let mut conn = sqlx::ConnectOptions::connect(
        &sqlx::sqlite::SqliteConnectOptions::new()
            .filename(install.data.join(DB_FILE))
            .foreign_keys(false),
    )
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('goal-7', 1, 'x', 'x', 'gone', 'g', '', 0)",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::Connection::close(conn).await.unwrap();

    let report = run(&install.data).await;
    assert_eq!(report.status, "fail");
    let issue = &report.issues[0];
    assert_eq!(
        (issue.check, issue.table.as_deref(), issue.id.as_deref()),
        ("foreign_key", Some("goals"), Some("goal-7"))
    );
    assert!(issue.action.contains("restore"), "{}", issue.action);
}

#[tokio::test]
async fn replay_key_problems_are_each_named() {
    let install = install().await;
    let key = IdentityPaths::new(&install.data).replay_key();

    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    let report = run(&install.data).await;
    assert_eq!(checks(&report), ["replay_key"]);
    assert!(report.issues[0].action.contains("chmod 600"));

    crate::storage::write_secret_file(&key, &[0x5a; 32]).unwrap();
    let report = run(&install.data).await;
    assert_eq!(checks(&report), ["replay_key"]);
    assert!(report.issues[0].detail.contains("cannot decrypt"));

    fs::remove_file(&key).unwrap();
    assert_eq!(checks(&run(&install.data).await), ["replay_key"]);

    fs::create_dir(&key).unwrap();
    fs::set_permissions(&key, fs::Permissions::from_mode(0o700)).unwrap();
    let report = run(&install.data).await;
    assert_eq!(checks(&report), ["replay_key"]);
    assert!(
        report.issues[0].detail.contains("cannot be read"),
        "{:?}",
        report.issues
    );
}

#[tokio::test]
async fn a_foreign_owner_token_is_reported_without_its_contents() {
    let install = install().await;
    let token = IdentityPaths::new(&install.data).owner_token();
    let foreign = "shp_owner_sentinel-9d41c";
    crate::storage::write_secret_file(&token, foreign.as_bytes()).unwrap();

    let report = run(&install.data).await;
    assert_eq!(checks(&report), ["owner_token"]);
    assert!(report.issues[0].action.contains("--reissue-owner-token"));
    let rendered = serde_json::to_string(&report).unwrap();
    assert!(!rendered.contains(foreign), "{rendered}");
}

#[tokio::test]
async fn an_owner_token_that_is_not_text_is_reported_as_a_finding() {
    let install = install().await;
    let token = IdentityPaths::new(&install.data).owner_token();
    crate::storage::write_secret_file(&token, &[0xff, 0xfe, 0x00]).unwrap();

    let report = run(&install.data).await;
    assert_eq!(checks(&report), ["owner_token"]);
    assert!(report.issues[0].detail.ends_with("is not text"));
}

// An upgraded binary meets a database whose columns predate later migrations.
#[tokio::test]
async fn a_database_awaiting_migrations_still_gets_its_report() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    FileReplayKeyProvider::provision(&IdentityPaths::new(&data).replay_key()).unwrap();
    let all = migrator();
    let before_claims_scope = all
        .iter()
        .position(|migration| migration.description == "claims_project_scope")
        .unwrap();
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(data.join(DB_FILE))
                .create_if_missing(true),
        )
        .await
        .unwrap();
    Migrator::with_migrations(all.iter().take(before_claims_scope).cloned().collect())
        .run(&pool)
        .await
        .unwrap();
    pool.close().await;

    let report = run(&data).await;
    assert!(report.passed(), "{:?}", report.issues);
    let pending = &report.schema.as_ref().unwrap().migrations_pending;
    assert_eq!(pending.len(), all.iter().count() - before_claims_scope);
    assert_eq!(report.expired_claims.as_ref().unwrap().count, 0);
}

// Reading a table through a damaged page fails: the report must survive it.
#[tokio::test]
async fn damaged_pages_still_get_a_report() {
    let install = install().await;
    let db = install.data.join(DB_FILE);
    let mut conn =
        sqlx::ConnectOptions::connect(&SqliteConnectOptions::new().filename(&db).read_only(true))
            .await
            .unwrap();
    let root: i64 = sqlx::query_scalar("SELECT rootpage FROM sqlite_master WHERE name = 'actors'")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    let page_size: i64 = sqlx::query_scalar("PRAGMA page_size")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    sqlx::Connection::close(conn).await.unwrap();
    let mut bytes = fs::read(&db).unwrap();
    let page = usize::try_from((root - 1) * page_size).unwrap();
    assert_eq!(bytes[page], 0x0d, "actors fits one table leaf page");
    // The first cell pointer follows the 8-byte leaf header; aim it off the page.
    bytes[page + 8..page + 10].copy_from_slice(&[0xff, 0xf0]);
    fs::write(&db, bytes).unwrap();
    let key = IdentityPaths::new(&install.data).replay_key();
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();

    let report = run(&install.data).await;
    assert_eq!(report.status, "fail");
    let (pages, files): (Vec<_>, Vec<_>) = report
        .issues
        .iter()
        .partition(|issue| issue.check == "page_check");
    assert!(!pages.is_empty(), "{:?}", report.issues);
    let files: Vec<_> = files.iter().map(|issue| issue.check).collect();
    assert_eq!(files, ["replay_key"], "the files are still checked");
    assert!(report.schema.is_none(), "no table is read through damage");
}

async fn alter(data: &Path, statement: &'static str) {
    let mut conn =
        sqlx::ConnectOptions::connect(&SqliteConnectOptions::new().filename(data.join(DB_FILE)))
            .await
            .unwrap();
    sqlx::query(statement).execute(&mut conn).await.unwrap();
    sqlx::Connection::close(conn).await.unwrap();
}

#[tokio::test]
async fn unreadable_credential_rows_leave_the_token_file_and_the_key_checked() {
    let install = install().await;
    alter(&install.data, "DROP TABLE credentials").await;
    let identity = IdentityPaths::new(&install.data);
    fs::set_permissions(identity.owner_token(), fs::Permissions::from_mode(0o644)).unwrap();
    crate::storage::write_secret_file(&identity.replay_key(), &[0x5a; 32]).unwrap();

    let report = run(&install.data).await;
    let details: Vec<(&str, &str)> = report
        .issues
        .iter()
        .map(|issue| (issue.check, issue.detail.as_str()))
        .collect();
    assert_eq!(
        checks(&report),
        ["missing_table", "owner_token", "owner_token", "replay_key"],
        "{details:?}"
    );
    assert!(details[1].1.starts_with("could not be read"), "{details:?}");
    assert!(details[2].1.contains("0600"), "{details:?}");
    assert!(details[3].1.contains("cannot decrypt"), "{details:?}");
}

#[tokio::test]
async fn a_failed_replay_check_keeps_the_owner_token_finding() {
    let install = install().await;
    alter(&install.data, "DROP TABLE idempotency").await;
    let token = IdentityPaths::new(&install.data).owner_token();
    crate::storage::write_secret_file(&token, b"shp_owner_foreign").unwrap();

    let report = run(&install.data).await;
    assert_eq!(
        checks(&report),
        ["missing_table", "owner_token", "replay_key"],
        "{:?}",
        report.issues
    );
    assert!(report.issues[1].detail.contains("does not match"));
    assert!(report.issues[1].action.contains("--reissue-owner-token"));
    assert!(report.issues[2].detail.starts_with("could not be read"));
}

#[tokio::test]
async fn a_pending_restore_is_reported_and_left_for_serve_to_finish() {
    let install = install().await;
    let journal = install.data.join("restore-journal.json");
    fs::write(&journal, b"{}").unwrap();

    let report = run(&install.data).await;
    assert!(checks(&report).contains(&"restore"), "{:?}", report.issues);
    assert_eq!(fs::read(&journal).unwrap(), b"{}");
}

#[tokio::test]
async fn a_running_daemon_keeps_doctor_out() {
    let install = install().await;
    let _held = DaemonLock::acquire(&install.data.join(LOCK_FILE)).unwrap();
    assert!(matches!(
        doctor(&install.data, test_clock().now()).await,
        Err(StorageError::DaemonLocked { .. })
    ));
}

#[tokio::test]
async fn a_missing_directory_or_database_is_reported_and_never_created() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("absent");
    assert_eq!(checks(&run(&missing).await), ["data_dir"]);
    assert!(!missing.exists());

    let empty = root.path().join("empty");
    fs::create_dir(&empty).unwrap();
    fs::set_permissions(&empty, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(checks(&run(&empty).await), ["database"]);
    assert!(!empty.join(DB_FILE).exists());
}
