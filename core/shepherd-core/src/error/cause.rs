use super::DomainError;
use crate::storage::StorageError;

impl DomainError {
    /// What an operator log may show of a storage failure: SQLite codes and
    /// messages, which name constraints but never values, plus our own
    /// findings. Variants whose text can quote stored content get a label.
    pub fn log_cause(&self) -> Option<String> {
        let DomainError::Storage(err) = self else {
            return None;
        };
        Some(match err {
            StorageError::Sqlx(err) => sqlx_cause(err),
            StorageError::Io(err) => format!("io: {:?}", err.kind()),
            StorageError::Corrupt(_) => "corrupt stored value".into(),
            StorageError::Migrate(_) => "migration failed".into(),
            StorageError::MvpDatabase { .. }
            | StorageError::ForeignDatabase { .. }
            | StorageError::Checkpoint { .. }
            | StorageError::SchemaMismatch { .. }
            | StorageError::Codec(_)
            | StorageError::CredentialFile(_)
            | StorageError::CredentialsChangedDuringBackup(_)
            | StorageError::DaemonLocked { .. }
            | StorageError::ChecksumMismatch { .. }
            | StorageError::InvalidManifest(_)
            | StorageError::Integrity(_)
            | StorageError::RestoreIncomplete { .. }
            | StorageError::WriteWaitTimedOut => err.to_string(),
        })
    }
}

fn sqlx_cause(err: &sqlx::Error) -> String {
    match err {
        sqlx::Error::Database(db) => format!(
            "sqlite {}: {}",
            db.code().as_deref().unwrap_or("?"),
            db.message()
        ),
        sqlx::Error::Io(err) => format!("io: {:?}", err.kind()),
        sqlx::Error::PoolTimedOut => "connection pool timed out".into(),
        sqlx::Error::PoolClosed => "connection pool closed".into(),
        sqlx::Error::WorkerCrashed => "database worker crashed".into(),
        sqlx::Error::RowNotFound => "row not found".into(),
        sqlx::Error::ColumnDecode { index, .. } => format!("column {index} failed to decode"),
        _ => "database driver error".into(),
    }
}
