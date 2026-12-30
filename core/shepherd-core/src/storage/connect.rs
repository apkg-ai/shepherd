use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{ConnectOptions, Connection, SqlSafeStr, SqlitePool};

use super::integrity::{PageCheck, check_database, replay_key_issue, summarize};
use super::rows::read_schema_meta;
use super::{IdempotencyCodec, StorageError, Store};
use crate::model::Clock;

pub const APPLICATION_ID: i64 = 1_397_248_068;
pub const SCHEMA_VERSION: i64 = 1;
pub const EXPORT_VERSION: &str = "2.0.0";

// Applied migrations are checksum-locked; schema changes land as new files.
const MIGRATIONS: &[(i64, &str, &str)] = &[
    (
        20_260_914_000_001,
        "baseline",
        include_str!("../../migrations/20260914000001_baseline.sql"),
    ),
    (
        20_260_926_000_001,
        "project_scope_indexes",
        include_str!("../../migrations/20260926000001_project_scope_indexes.sql"),
    ),
    // Unfiltered default task page order; tasks_project leads with status/phase.
    (
        20_261_002_000_001,
        "tasks_page_index",
        include_str!("../../migrations/20261002000001_tasks_page_index.sql"),
    ),
    (
        20_261_012_000_001,
        "documents_page_indexes",
        include_str!("../../migrations/20261012000001_documents_page_indexes.sql"),
    ),
    (
        20_261_023_000_001,
        "submissions_page_index",
        include_str!("../../migrations/20261023000001_submissions_page_index.sql"),
    ),
    (
        20_261_025_000_001,
        "immutable_event_revision",
        include_str!("../../migrations/20261025000001_immutable_event_revision.sql"),
    ),
    (
        20_261_129_000_001,
        "idempotency_expiry_index",
        include_str!("../../migrations/20261129000001_idempotency_expiry_index.sql"),
    ),
    (
        20_261_129_000_002,
        "system_actor",
        include_str!("../../migrations/20261129000002_system_actor.sql"),
    ),
    (
        20_261_129_000_003,
        "claims_project_scope",
        include_str!("../../migrations/20261129000003_claims_project_scope.sql"),
    ),
    (
        20_261_201_000_001,
        "import_id_map",
        include_str!("../../migrations/20261201000001_import_id_map.sql"),
    ),
    (
        20_261_226_000_001,
        "pull_request_requirement",
        include_str!("../../migrations/20261226000001_pull_request_requirement.sql"),
    ),
    (
        20_261_227_000_001,
        "client_session",
        include_str!("../../migrations/20261227000001_client_session.sql"),
    ),
    (
        20_261_227_000_002,
        "claim_lease_seconds",
        include_str!("../../migrations/20261227000002_claim_lease_seconds.sql"),
    ),
    (
        20_261_229_000_001,
        "task_learnings",
        include_str!("../../migrations/20261229000001_task_learnings.sql"),
    ),
    (
        20_261_230_000_001,
        "project_memory",
        include_str!("../../migrations/20261230000001_project_memory.sql"),
    ),
];
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";
// SQLite file format: 100-byte header, application_id big-endian at offset 68.
const HEADER_LEN: usize = 100;
const APPLICATION_ID_OFFSET: usize = 68;

pub struct StoreOptions {
    pub db_path: PathBuf,
    /// None resolves to the archived MVP default `~/.shepherd/shepherd.db`.
    pub mvp_db_path: Option<PathBuf>,
    pub clock: Arc<dyn Clock>,
    pub codec: Arc<dyn IdempotencyCodec>,
}

pub async fn open(options: StoreOptions) -> Result<Store, StorageError> {
    let path = &options.db_path;
    if is_mvp_path(path, options.mvp_db_path.as_deref()) {
        return Err(StorageError::MvpDatabase { path: path.clone() });
    }
    let foreign = || StorageError::ForeignDatabase { path: path.clone() };

    // Foreign files are rejected from raw bytes: any SQLite open can create -shm/-wal siblings.
    let fresh = match probe_header(path)? {
        HeaderProbe::Missing | HeaderProbe::Empty => true,
        HeaderProbe::NotSqlite => return Err(foreign()),
        HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID => false,
        HeaderProbe::Sqlite { .. } => return Err(foreign()),
    };

    if !fresh {
        // Reject before any write: never modify a database we will not open.
        match probe_schema_meta(path).await {
            SchemaProbe::V1 => {}
            SchemaProbe::Mismatch {
                version,
                export_version,
            } => {
                return Err(StorageError::SchemaMismatch {
                    version,
                    export_version,
                });
            }
            SchemaProbe::MissingMeta | SchemaProbe::Malformed => return Err(foreign()),
            SchemaProbe::Unreadable => {}
        }
    }

    let pool = build_pool(path).await?;
    let created = if fresh { file_identity(path) } else { None };
    if let Err(err) = initialize(&pool, path, fresh, options.codec.as_ref()).await {
        pool.close().await;
        // Clean up our failed init; a ForeignDatabase is a foreign file we must not delete.
        if fresh && !matches!(err, StorageError::ForeignDatabase { .. }) {
            remove_unless_landed(path, created);
        }
        return Err(err);
    }
    let staging = staging_dir(path);
    sweep_staging(&staging);
    Ok(Store::new(pool, options.clock, options.codec, staging))
}

/// Diagnostic-only mode (plan/13): the same file refusals as [`open`], then a
/// read-only connection with no migration, checkpoint or staging sweep, so
/// whatever the startup checks found is served as it is and never written.
pub async fn open_diagnostic(options: StoreOptions) -> Result<Store, StorageError> {
    let path = &options.db_path;
    if is_mvp_path(path, options.mvp_db_path.as_deref()) {
        return Err(StorageError::MvpDatabase { path: path.clone() });
    }
    let foreign = || StorageError::ForeignDatabase { path: path.clone() };
    match probe_header(path)? {
        HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID => {}
        HeaderProbe::Missing | HeaderProbe::Empty => {
            return Err(StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no database at {}", path.display()),
            )));
        }
        HeaderProbe::NotSqlite | HeaderProbe::Sqlite { .. } => return Err(foreign()),
    }
    match probe_schema_meta(path).await {
        SchemaProbe::V1 | SchemaProbe::Unreadable => {}
        SchemaProbe::Mismatch {
            version,
            export_version,
        } => {
            return Err(StorageError::SchemaMismatch {
                version,
                export_version,
            });
        }
        SchemaProbe::MissingMeta | SchemaProbe::Malformed => return Err(foreign()),
    }
    let pool = read_only_pool(path, 8).await?;
    Ok(Store::new(
        pool,
        options.clock,
        options.codec,
        staging_dir(path),
    ))
}

/// Without a WAL the main file is the whole database and the daemon lock
/// rules out a writer, so it opens immutable and leaves no sidecars behind.
pub(crate) async fn read_only_pool(
    path: &Path,
    max_connections: u32,
) -> Result<SqlitePool, StorageError> {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    Ok(SqlitePoolOptions::new()
        .max_connections(max_connections)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(path)
                .read_only(true)
                .immutable(!Path::new(&wal).exists()),
        )
        .await?)
}

// Beside the database, so staging competes for the same disk (plan/13: 507).
fn staging_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("staging")
}

// Only the lock holder opens the store, so leftovers are a crashed import's.
fn sweep_staging(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(crate::portability::STAGING_PREFIX)
        {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

// Release targets are Unix only (plan/13), so dev+ino is a stable file identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    dev: u64,
    ino: u64,
}

fn file_identity(path: &Path) -> Option<FileIdentity> {
    std::fs::metadata(path).ok().map(|meta| FileIdentity {
        dev: meta.dev(),
        ino: meta.ino(),
    })
}

// Keep the db if the close-time checkpoint landed; else remove it and its WAL sidecars.
// Only files this open created are removed: a replacement swapped into the path survives.
fn remove_unless_landed(path: &Path, created: Option<FileIdentity>) {
    let landed = matches!(
        probe_header(path),
        Ok(HeaderProbe::Sqlite { application_id }) if application_id == APPLICATION_ID
    );
    if landed {
        return;
    }
    if file_identity(path) != created {
        return;
    }
    for suffix in ["", "-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        let _ = std::fs::remove_file(Path::new(&sidecar));
    }
}

async fn initialize(
    pool: &SqlitePool,
    path: &Path,
    fresh: bool,
    codec: &dyn IdempotencyCodec,
) -> Result<(), StorageError> {
    if fresh {
        ensure_empty_schema(pool, path).await?;
    } else {
        // Never migrate a damaged database (plan/13 startup checks), nor one
        // whose records this key cannot open (plan/12); both read baseline tables.
        let mut conn = pool.acquire().await?;
        check_database(&mut conn, PageCheck::Quick).await?;
        if let Some(issue) = replay_key_issue(&mut conn, codec).await? {
            return Err(StorageError::Integrity(summarize(&[issue])));
        }
    }
    migrator().run(pool).await?;
    if fresh {
        checkpoint_identity(pool, path).await?;
    }
    verify_identity(pool).await
}

// A file appearing between the header probe and this write must not receive the baseline.
async fn ensure_empty_schema(pool: &SqlitePool, path: &Path) -> Result<(), StorageError> {
    let objects: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_master")
        .fetch_one(pool)
        .await?;
    if objects != 0 {
        return Err(StorageError::ForeignDatabase {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

// wal_checkpoint(TRUNCATE) reports contention via its result row, not an error.
async fn checkpoint_identity(pool: &SqlitePool, path: &Path) -> Result<(), StorageError> {
    let (busy, _, _) = sqlx::query_as::<_, (i64, i64, i64)>("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(pool)
        .await?;
    let landed = busy == 0
        && matches!(
            probe_header(path)?,
            HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID
        );
    if !landed {
        return Err(StorageError::Checkpoint {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

fn is_mvp_path(db_path: &Path, configured: Option<&Path>) -> bool {
    let mvp = match configured {
        Some(path) => path.to_path_buf(),
        None => match std::env::home_dir() {
            Some(home) => home.join(".shepherd").join("shepherd.db"),
            None => return false,
        },
    };
    if db_path == mvp {
        return true;
    }
    // Catch `..` segments and symlinks; both sides must exist to canonicalize.
    match (std::fs::canonicalize(db_path), std::fs::canonicalize(&mvp)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub(crate) enum HeaderProbe {
    Missing,
    Empty,
    NotSqlite,
    Sqlite { application_id: i64 },
}

pub(crate) fn probe_header(path: &Path) -> Result<HeaderProbe, StorageError> {
    let mut file = match std::fs::File::open(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(HeaderProbe::Missing);
        }
        Err(err) => return Err(err.into()),
        Ok(file) => file,
    };
    let mut header = [0u8; HEADER_LEN];
    let mut filled = 0;
    while filled < HEADER_LEN {
        let read = file.read(&mut header[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    if filled == 0 {
        return Ok(HeaderProbe::Empty);
    }
    if filled < HEADER_LEN || !header.starts_with(SQLITE_MAGIC) {
        return Ok(HeaderProbe::NotSqlite);
    }
    let offset = APPLICATION_ID_OFFSET;
    let application_id = i32::from_be_bytes([
        header[offset],
        header[offset + 1],
        header[offset + 2],
        header[offset + 3],
    ]);
    Ok(HeaderProbe::Sqlite {
        application_id: i64::from(application_id),
    })
}

enum SchemaProbe {
    V1,
    Mismatch {
        version: i64,
        export_version: String,
    },
    MissingMeta,
    // Read-only open failed: our own db mid-WAL-recovery; the RW open recovers it.
    Unreadable,
    // Connected, but the metadata query or decode failed.
    Malformed,
}

async fn probe_schema_meta(path: &Path) -> SchemaProbe {
    let Ok(mut conn) = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await
    else {
        return SchemaProbe::Unreadable;
    };
    let has_table = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='schema_meta'",
    )
    .fetch_one(&mut conn)
    .await;
    let probe = match has_table {
        Ok(0) => SchemaProbe::MissingMeta,
        Err(_) => SchemaProbe::Malformed,
        Ok(_) => {
            match sqlx::query_as::<_, (i64, String)>(
                "SELECT version, export_version FROM schema_meta",
            )
            .fetch_optional(&mut conn)
            .await
            {
                Ok(Some((version, export_version)))
                    if version == SCHEMA_VERSION && export_version == EXPORT_VERSION =>
                {
                    SchemaProbe::V1
                }
                Ok(Some((version, export_version))) => SchemaProbe::Mismatch {
                    version,
                    export_version,
                },
                Ok(None) => SchemaProbe::MissingMeta,
                Err(_) => SchemaProbe::Malformed,
            }
        }
    };
    conn.close().await.ok();
    probe
}

/// Shared by the daemon pool and the online backup snapshot so a checkpoint delays a copy instead of failing with SQLITE_BUSY.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);

async fn build_pool(path: &Path) -> Result<SqlitePool, StorageError> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT);
    Ok(SqlitePoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await?)
}

fn migration(&(version, name, sql): &(i64, &'static str, &'static str)) -> Migration {
    Migration::new(
        version,
        name.into(),
        MigrationType::Simple,
        sql.into_sql_str(),
        false,
    )
}

pub(crate) fn migrator() -> Migrator {
    Migrator::with_migrations(MIGRATIONS.iter().map(migration).collect())
}

async fn verify_identity(pool: &SqlitePool) -> Result<(), StorageError> {
    let id = sqlx::query_scalar::<_, i64>("PRAGMA application_id")
        .fetch_one(pool)
        .await?;
    let meta = read_schema_meta(pool).await?;
    if id != APPLICATION_ID
        || meta.version != SCHEMA_VERSION
        || meta.export_version != EXPORT_VERSION
    {
        return Err(StorageError::SchemaMismatch {
            version: meta.version,
            export_version: meta.export_version,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod migration_tests;
