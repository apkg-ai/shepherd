use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use sqlx::SqliteConnection;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqliteLockingMode, SqlitePoolOptions,
    SqliteSynchronous,
};
use tempfile::TempPath;
use uuid::Uuid;

use super::row::{event_row, row};
use super::{ImportRecord, invalid};
use crate::error::DomainError;
use crate::portability::section::Section;
use crate::storage::{StorageError, migrator};

pub(crate) const STAGING_PREFIX: &str = "import-";
pub(super) const PROJECT: &str = "project";
const CLAIM: &str = "claim";

// The staging copy of the schema runs without foreign keys: members arrive in
// any order, and checks report each dangling reference with its pointer.
const SETUP: &str = "DELETE FROM actors; \
     CREATE TABLE id_map (old_id TEXT PRIMARY KEY NOT NULL, kind TEXT NOT NULL, \
     idx INTEGER NOT NULL, new_id TEXT) STRICT;";

pub(super) struct Staging {
    conn: SqliteConnection,
    // After the connection, so it drops last; dropping deletes the file.
    file: TempPath,
}

impl Staging {
    pub(super) async fn create(dir: &Path) -> Result<Self, DomainError> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(io_failure)?;
        let file = tempfile::Builder::new()
            .prefix(STAGING_PREFIX)
            .suffix(".db")
            .tempfile_in(dir)
            .map_err(io_failure)?
            .into_temp_path();
        let options = SqliteConnectOptions::new()
            .filename(&file)
            .journal_mode(SqliteJournalMode::Off)
            .synchronous(SqliteSynchronous::Off)
            .locking_mode(SqliteLockingMode::Exclusive)
            .foreign_keys(false);
        // Migrating through a pool keeps import futures Send: sqlx's Acquire
        // bound on `&mut SqliteConnection` defeats that proof.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(StorageError::from)?;
        migrator().run(&pool).await.map_err(StorageError::from)?;
        let mut conn = pool.acquire().await.map_err(StorageError::from)?.detach();
        pool.close().await;
        sqlx::raw_sql(SETUP)
            .execute(&mut conn)
            .await
            .map_err(StorageError::from)?;
        Ok(Self { conn, file })
    }

    pub(super) fn connection(&mut self) -> &mut SqliteConnection {
        &mut self.conn
    }

    pub(super) fn into_parts(self) -> (SqliteConnection, TempPath) {
        (self.conn, self.file)
    }

    pub(super) async fn add(
        &mut self,
        index: usize,
        record: &ImportRecord,
    ) -> Result<(), DomainError> {
        let kind = record.section().map_or(PROJECT, Section::name);
        let idx = i64::try_from(index).unwrap_or(i64::MAX);
        // Events stage by position; their UUIDs join the id map in transform.
        if let ImportRecord::Event(event) = record {
            return event_row(idx, event)?
                .insert(&mut self.conn)
                .await
                .map_err(|err| rejected(err, kind, idx));
        }
        let (id, row) = row(record)?;
        self.register(id, kind, idx).await?;
        if let ImportRecord::Session(session) = record {
            self.register_claim(session.claim_id, idx).await?;
        }
        row.insert(&mut self.conn)
            .await
            .map_err(|err| rejected(err, kind, idx))
    }

    async fn register(&mut self, id: Uuid, kind: &str, idx: i64) -> Result<(), DomainError> {
        let inserted = sqlx::query(
            "INSERT INTO id_map (old_id, kind, idx) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )
        .bind(id.to_string())
        .bind(kind)
        .bind(idx)
        .execute(&mut self.conn)
        .await
        .map_err(StorageError::from)?;
        if inserted.rows_affected() == 0 {
            return Err(invalid(
                pointer(kind, idx, "id"),
                "repeats the id of another record",
            ));
        }
        Ok(())
    }

    // Sessions of one claim share its historical id; nothing else may.
    async fn register_claim(&mut self, claim: Uuid, idx: i64) -> Result<(), DomainError> {
        let existing: Option<String> =
            sqlx::query_scalar("SELECT kind FROM id_map WHERE old_id = ?1")
                .bind(claim.to_string())
                .fetch_optional(&mut self.conn)
                .await
                .map_err(StorageError::from)?;
        match existing.as_deref() {
            Some(CLAIM) => Ok(()),
            Some(_) => Err(invalid(
                pointer(Section::Sessions.name(), idx, "claim_id"),
                "repeats the id of another record",
            )),
            None => {
                sqlx::query("INSERT INTO id_map (old_id, kind, idx) VALUES (?1, ?2, ?3)")
                    .bind(claim.to_string())
                    .bind(CLAIM)
                    .bind(idx)
                    .execute(&mut self.conn)
                    .await
                    .map_err(StorageError::from)?;
                Ok(())
            }
        }
    }
}

/// The JSON Pointer of a staged record's member (`field` empty for the record).
pub(super) fn pointer(kind: &str, idx: i64, field: &str) -> String {
    let base = if kind == PROJECT {
        format!("/{PROJECT}")
    } else {
        format!("/{kind}/{idx}")
    };
    if field.is_empty() {
        base
    } else {
        format!("{base}/{field}")
    }
}

fn io_failure(err: std::io::Error) -> DomainError {
    if err.kind() == std::io::ErrorKind::StorageFull {
        DomainError::InsufficientStorage
    } else {
        StorageError::Io(err).into()
    }
}

// Schema constraints the record broke on its own (CHECK, UNIQUE, NOT NULL).
fn rejected(err: sqlx::Error, kind: &str, idx: i64) -> DomainError {
    use sqlx::error::ErrorKind;
    match &err {
        sqlx::Error::Database(db)
            if matches!(
                db.kind(),
                ErrorKind::UniqueViolation
                    | ErrorKind::CheckViolation
                    | ErrorKind::NotNullViolation
            ) =>
        {
            invalid(pointer(kind, idx, ""), db.message().to_string())
        }
        _ => StorageError::from(err).into(),
    }
}
