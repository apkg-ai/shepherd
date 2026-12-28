mod command_tx;
mod connect;
pub mod integrity;
pub mod maintenance;
#[cfg(any(test, feature = "test-support"))]
pub mod rows;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) mod rows;
mod transaction;

pub(crate) use command_tx::CommandTx;
pub use connect::{
    APPLICATION_ID, EXPORT_VERSION, SCHEMA_VERSION, StoreOptions, open, open_diagnostic,
};
pub(crate) use connect::{BUSY_TIMEOUT, HeaderProbe, migrator, probe_header, read_only_pool};
pub use transaction::{
    AesGcmCodec, DaemonLock, FileReplayKeyProvider, TxFuture, UnavailableCodec,
    verify_secret_file_mode, write_secret_file,
};

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sqlx::SqlitePool;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::model::{ActorId, Clock, EventId, ProjectId};

/// Broadcast backlog per subscriber; a receiver this far behind lags out and
/// must resynchronize from persisted history (plan/08).
pub const EVENT_CHANNEL_CAPACITY: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventNotice {
    pub project_id: ProjectId,
    pub last_event_id: EventId,
}

pub struct Store {
    pool: SqlitePool,
    clock: Arc<dyn Clock>,
    codec: Arc<dyn IdempotencyCodec>,
    events_tx: broadcast::Sender<EventNotice>,
    staging_dir: PathBuf,
    write_turn: Arc<tokio::sync::Mutex<()>>,
    write_wait: Duration,
    #[cfg(any(test, feature = "test-support"))]
    pub failpoint: std::sync::atomic::AtomicU8,
}

impl Store {
    pub(crate) fn new(
        pool: SqlitePool,
        clock: Arc<dyn Clock>,
        codec: Arc<dyn IdempotencyCodec>,
        staging_dir: PathBuf,
    ) -> Self {
        Self {
            pool,
            clock,
            codec,
            events_tx: broadcast::channel(EVENT_CHANNEL_CAPACITY).0,
            staging_dir,
            write_turn: Arc::new(tokio::sync::Mutex::new(())),
            write_wait: command_tx::WRITE_WAIT,
            #[cfg(any(test, feature = "test-support"))]
            failpoint: std::sync::atomic::AtomicU8::new(0),
        }
    }

    /// One notice per project a commit appended events to; subscribers re-read
    /// persisted history, never the notice alone (plan/05 step 7).
    pub fn subscribe_events(&self) -> broadcast::Receiver<EventNotice> {
        self.events_tx.subscribe()
    }

    pub(crate) fn notify_events(&self, notices: Vec<EventNotice>) {
        for notice in notices {
            // No receivers is not a failure; committed work already stands.
            let _ = self.events_tx.send(notice);
        }
    }

    // crate-internal in production: downstream crates must not bypass command_transaction.
    #[cfg(any(test, feature = "test-support"))]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Health's liveness probe: the database still answers a query.
    pub async fn ping(&self) -> Result<(), StorageError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Waits for checked-out connections to return, then closes the pool.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// Where imports stage before their merge (plan/13).
    pub fn staging_dir(&self) -> &std::path::Path {
        &self.staging_dir
    }

    pub fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }

    pub fn codec(&self) -> &dyn IdempotencyCodec {
        self.codec.as_ref()
    }

    // Cloneable handle for command closures that outlive a `&self` borrow.
    pub(crate) fn codec_arc(&self) -> Arc<dyn IdempotencyCodec> {
        Arc::clone(&self.codec)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("archived MVP database at {path}; refusing to open or modify it")]
    MvpDatabase { path: PathBuf },
    #[error("foreign or nonempty non-v1 database at {path}; refusing to open or modify it")]
    ForeignDatabase { path: PathBuf },
    #[error("initialization checkpoint did not complete; retry the open: {path}")]
    Checkpoint { path: PathBuf },
    #[error("schema identity mismatch: version {version}, export_version {export_version}")]
    SchemaMismatch {
        version: i64,
        export_version: String,
    },
    #[error("corrupt stored value: {0}")]
    Corrupt(String),
    #[error("idempotency codec: {0}")]
    Codec(String),
    #[error("credential file: {0}")]
    CredentialFile(String),
    #[error("another daemon holds the lock at {path}")]
    DaemonLocked { path: PathBuf },
    #[error("the daemon's credentials changed while this backup ran ({0}); run the backup again")]
    CredentialsChangedDuringBackup(String),
    #[error("checksum mismatch for {file}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        file: String,
        expected: String,
        actual: String,
    },
    #[error("invalid backup manifest: {0}")]
    InvalidManifest(String),
    #[error("database integrity check failed: {0}")]
    Integrity(String),
    #[error(
        "restore did not complete ({reason}); the next serve, backup or restore \
         finishes it, and the previous files are preserved in {recovery}"
    )]
    RestoreIncomplete { reason: String, recovery: String },
    #[error("timed out waiting for the write lock")]
    WriteWaitTimedOut,
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    #[error(transparent)]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub struct IdempotencyAad<'a> {
    pub actor_id: &'a ActorId,
    pub key: &'a Uuid,
    pub request_hash: &'a str,
}

impl IdempotencyAad<'_> {
    pub fn text(&self) -> String {
        format!("{}\n{}\n{}", self.actor_id, self.key, self.request_hash)
    }
}

pub struct SealedResponse {
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
}

pub trait ReplayKeyProvider: Send + Sync {
    fn key(&self) -> &[u8; 32];
}

// Raw-AAD methods are the implementation surface; session CSRF-at-rest reuses
// them with the session id as AAD (plan/12).
pub trait IdempotencyCodec: Send + Sync {
    fn seal_bytes(&self, aad: &[u8], plaintext: &[u8]) -> Result<SealedResponse, StorageError>;

    fn open_bytes(&self, aad: &[u8], sealed: &SealedResponse) -> Result<Vec<u8>, StorageError>;

    fn seal(
        &self,
        aad: &IdempotencyAad<'_>,
        plaintext: &[u8],
    ) -> Result<SealedResponse, StorageError> {
        self.seal_bytes(aad.text().as_bytes(), plaintext)
    }

    fn open(
        &self,
        aad: &IdempotencyAad<'_>,
        sealed: &SealedResponse,
    ) -> Result<Vec<u8>, StorageError> {
        self.open_bytes(aad.text().as_bytes(), sealed)
    }
}

#[cfg(any(test, feature = "test-support"))]
pub struct TestKeyProvider(pub [u8; 32]);

#[cfg(any(test, feature = "test-support"))]
impl ReplayKeyProvider for TestKeyProvider {
    fn key(&self) -> &[u8; 32] {
        &self.0
    }
}

// Deliberately insecure stand-in proving the codec plumbing; production uses AesGcmCodec.
#[cfg(any(test, feature = "test-support"))]
pub struct TestCodec {
    provider: Arc<dyn ReplayKeyProvider>,
}

#[cfg(any(test, feature = "test-support"))]
impl TestCodec {
    pub fn new(provider: Arc<dyn ReplayKeyProvider>) -> Self {
        Self { provider }
    }

    fn keystream(&self, nonce: &[u8], data: &[u8]) -> Result<Vec<u8>, StorageError> {
        if nonce.len() != 12 {
            return Err(StorageError::Codec("nonce must be 12 bytes".into()));
        }
        let key = self.provider.key();
        Ok(data
            .iter()
            .enumerate()
            .map(|(i, byte)| byte ^ key[i % key.len()] ^ nonce[i % nonce.len()])
            .collect())
    }

    fn tag(&self, nonce: &[u8], aad: &[u8], plaintext: &[u8]) -> [u8; 8] {
        let mut acc: u64 = 0xcbf2_9ce4_8422_2325;
        for part in [self.provider.key().as_slice(), nonce, aad, plaintext] {
            for byte in part {
                acc = (acc ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
            }
            acc = acc.wrapping_add(1);
        }
        acc.to_be_bytes()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl IdempotencyCodec for TestCodec {
    fn seal_bytes(&self, aad: &[u8], plaintext: &[u8]) -> Result<SealedResponse, StorageError> {
        let nonce =
            uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).as_bytes()[..12].to_vec();
        let mut ciphertext = self.keystream(&nonce, plaintext)?;
        ciphertext.extend_from_slice(&self.tag(&nonce, aad, plaintext));
        Ok(SealedResponse { ciphertext, nonce })
    }

    fn open_bytes(&self, aad: &[u8], sealed: &SealedResponse) -> Result<Vec<u8>, StorageError> {
        let split = sealed
            .ciphertext
            .len()
            .checked_sub(8)
            .ok_or_else(|| StorageError::Codec("sealed response too short".into()))?;
        let (body, found_tag) = sealed.ciphertext.split_at(split);
        let plaintext = self.keystream(&sealed.nonce, body)?;
        if self.tag(&sealed.nonce, aad, &plaintext) != found_tag {
            return Err(StorageError::Codec("authentication failed".into()));
        }
        Ok(plaintext)
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod failpoint {
    pub const AFTER_LEASE_CLOSE: u8 = 1;
    pub const AFTER_SESSION_INSERT: u8 = 2;
    pub const AFTER_TASK_UPDATE: u8 = 3;
    pub const AFTER_EVENT_INSERT: u8 = 4;
    /// Fails every export page after the first.
    pub const EXPORT_PAGE: u8 = 5;
    /// Fails an import after its rows are copied, before its events.
    pub const IMPORT_MERGE: u8 = 6;
    /// Fails a claim sweep before it touches a claim.
    pub const SWEEP: u8 = 7;
    /// After a keyed command commits, before it replies.
    pub const AFTER_COMMIT: u8 = 8;
    /// Added to a point reached through [`hit`]: print [`PAUSED`] and wait
    /// there forever, so a test can stop or kill the process mid-command.
    pub const PAUSE: u8 = 0x80;
    pub const PAUSED: &str = "shepherd-failpoint-paused";

    pub fn check(active: u8, point: u8) -> Result<(), super::StorageError> {
        if active == point {
            Err(super::StorageError::Corrupt(format!(
                "failpoint triggered: {point}"
            )))
        } else {
            Ok(())
        }
    }

    pub async fn hit(active: u8, point: u8) -> Result<(), super::StorageError> {
        if active == point | PAUSE {
            announce_pause(point);
            std::future::pending::<()>().await;
        }
        check(active, point)
    }

    // Straight to stdout, past libtest's capture: a parent process waits for this line.
    fn announce_pause(point: u8) {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{PAUSED} {point}");
        let _ = out.flush();
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::path::Path;
    use std::sync::Arc;

    use super::{Store, StoreOptions, TestCodec, TestKeyProvider};
    use crate::commands::CommandContext;
    use crate::model::{
        Actor, ActorId, ActorKind, CommandId, Document, DocumentCreate, DocumentKind,
        DocumentOwner, ProjectId, TaskId, TestClock,
    };

    pub fn test_clock() -> Arc<TestClock> {
        Arc::new(TestClock::new("2026-09-14T00:00:00Z".parse().unwrap()))
    }

    /// Explicit test-only identity bypass: registers an actor without a
    /// credential. Production actors exist only via owner bootstrap and
    /// createAgent (plan step 007).
    pub async fn seed_actor(store: &Store, kind: ActorKind, label: &str) -> Actor {
        let now = store.clock().now();
        let actor = Actor {
            id: ActorId::generate(now),
            kind,
            label: label.to_string(),
            revoked: false,
            created_at: now,
        };
        let inserted = actor.clone();
        store
            .command_transaction(|tx| {
                Box::pin(async move { super::rows::insert_actor(tx, &inserted).await })
            })
            .await
            .unwrap();
        actor
    }

    /// Command-driven task document fixture shared by unit and integration
    /// tests: one empty document of the given kind through the public command.
    pub async fn create_task_document(
        store: &Store,
        actor: &Actor,
        project: ProjectId,
        task: TaskId,
        kind: DocumentKind,
    ) -> Document {
        let now = store.clock().now();
        store
            .create_document(
                CommandContext {
                    actor: actor.clone(),
                    command_id: CommandId::generate(now),
                    idempotency_key: uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
                    request_hash: None,
                    expected_revision: None,
                },
                project,
                DocumentCreate {
                    owner: DocumentOwner::Task(task),
                    kind,
                    title: format!("{} doc", kind.as_str()),
                    body: String::new(),
                    links: Vec::new(),
                },
                "test-doc-hash",
            )
            .await
            .unwrap()
            .into_inner()
    }

    /// Every row of every table, `quote()`d and sorted: two snapshots are equal
    /// exactly when the stored content is, whatever the file bytes or WAL.
    pub async fn table_contents(conn: &mut sqlx::SqliteConnection) -> Vec<(String, Vec<String>)> {
        let tables: Vec<String> =
            sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
                .fetch_all(&mut *conn)
                .await
                .unwrap();
        let mut contents = Vec::new();
        for table in tables {
            let columns: Vec<String> =
                sqlx::query_scalar("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
                    .bind(&table)
                    .fetch_all(&mut *conn)
                    .await
                    .unwrap();
            let row = columns
                .iter()
                .map(|column| format!("quote(\"{column}\")"))
                .collect::<Vec<_>>()
                .join(" || '|' || ");
            let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT {row} AS r FROM \"{table}\" ORDER BY r"
            )))
            .fetch_all(&mut *conn)
            .await
            .unwrap();
            contents.push((table, rows));
        }
        contents
    }

    pub fn store_options(dir: &Path, db_name: &str, clock: Arc<TestClock>) -> StoreOptions {
        StoreOptions {
            db_path: dir.join(db_name),
            mvp_db_path: Some(dir.join("mvp").join("shepherd.db")),
            clock,
            codec: Arc::new(TestCodec::new(Arc::new(TestKeyProvider([3; 32])))),
        }
    }

    fn test_uuid() -> String {
        uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string()
    }

    /// Direct-SQL claim fixture: no public command can claim until step 009.
    pub async fn seed_claim(
        pool: &sqlx::SqlitePool,
        task: crate::model::TaskId,
        actor: crate::model::ActorId,
        phase: &str,
        status: &str,
        acquired_at: &str,
        expires_at: &str,
    ) -> String {
        let id = test_uuid();
        sqlx::query(
            "INSERT INTO claims (id, task_id, actor_id, phase, acquired_at, expires_at, \
             status, task_revision, lease_hash, project_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 'hash', \
             (SELECT project_id FROM tasks WHERE id = ?2))",
        )
        .bind(&id)
        .bind(task.to_string())
        .bind(actor.to_string())
        .bind(phase)
        .bind(acquired_at)
        .bind(expires_at)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    /// Direct-SQL session + submission fixture: review rows land in step 012.
    pub async fn seed_submission(
        pool: &sqlx::SqlitePool,
        task: crate::model::TaskId,
        producer: crate::model::ActorId,
        status: &str,
        now: &str,
    ) -> String {
        let session = test_uuid();
        let id = test_uuid();
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, started_at, \
             ended_at, outcome, summary, failure_reason, document_revision_ids, links) \
             VALUES (?1, ?2, ?5, ?3, 'execute', ?4, ?4, 'succeeded', '', '', '[]', '[]')",
        )
        .bind(&session)
        .bind(task.to_string())
        .bind(producer.to_string())
        .bind(now)
        .bind(test_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO submissions (id, revision, created_at, updated_at, task_id, kind, \
             producer_id, document_revision_ids, session_id, policy, status, \
             created_context_revision) VALUES (?1, 1, ?2, ?2, ?3, 'work', ?4, '[]', ?5, \
             'human', ?6, 1)",
        )
        .bind(&id)
        .bind(now)
        .bind(task.to_string())
        .bind(producer.to_string())
        .bind(&session)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }
}

#[cfg(test)]
mod tests;
