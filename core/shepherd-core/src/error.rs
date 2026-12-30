use crate::storage::StorageError;

#[derive(Debug, thiserror::Error)]
pub enum DomainError {
    #[error("resource not found")]
    NotFound,
    #[error("authentication required")]
    Unauthenticated,
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("idempotency key was reused with a different request")]
    IdempotencyConflict,
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict { expected: i64, actual: i64 },
    #[error("expected revision required for this command")]
    PreconditionRequired,
    #[error("validation failed on {field}: {message}")]
    Validation {
        field: &'static str,
        message: String,
    },
    #[error("invalid cursor: {0}")]
    InvalidCursor(String),
    #[error("duplicate task type key: {key}")]
    DuplicateTaskTypeKey { key: String },
    #[error("resource is archived")]
    ArchivedScope,
    #[error("resource or scope is terminal")]
    TerminalScope,
    #[error("resource has active work: {0}")]
    ActiveWork(String),
    #[error("dependency would create a cycle")]
    DependencyCycle,
    #[error("dependency endpoints are out of scope: {0}")]
    ScopeMismatch(String),
    #[error("graph exceeds contract bounds: {nodes} nodes, {dependencies} dependencies")]
    GraphTooLarge { nodes: i64, dependencies: i64 },
    #[error("context exceeds the response budget; fetch the oversized revision via {continuation}")]
    ContextTooLarge { continuation: String },
    #[error("invalid state transition: {0}")]
    InvalidState(String),
    #[error("lease token is invalid or the claim is not active")]
    LeaseInvalid,
    #[error("task is not eligible: {0}")]
    NotEligible(String),
    #[error("caller does not match the submission review policy: {0}")]
    ReviewerPolicy(String),
    #[error("producer cannot review its own submission")]
    ProducerCannotReview,
    #[error("submission is not the pending submission: {0}")]
    SubmissionSuperseded(String),
    #[error("invalid import at {pointer}: {message}")]
    InvalidImport { pointer: String, message: String },
    #[error("not enough disk space to stage or commit the import")]
    InsufficientStorage,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl From<sqlx::Error> for DomainError {
    fn from(err: sqlx::Error) -> Self {
        DomainError::Storage(StorageError::from(err))
    }
}

impl DomainError {
    /// Stable Problem codes (plan/07); the server maps them to wire responses in step 015.
    pub fn code(&self) -> &'static str {
        match self {
            DomainError::NotFound => "not_found",
            DomainError::Unauthenticated => "unauthenticated",
            DomainError::Forbidden(_) => "forbidden",
            DomainError::IdempotencyConflict => "idempotency_conflict",
            DomainError::RevisionConflict { .. } => "revision_conflict",
            DomainError::PreconditionRequired => "precondition_required",
            DomainError::Validation { .. } => "validation_error",
            DomainError::InvalidCursor(_) => "invalid_cursor",
            // Wire code undecided until step 015; plan/07's 409 list has no duplicate-key entry.
            DomainError::DuplicateTaskTypeKey { .. } => "validation_error",
            DomainError::ArchivedScope => "terminal",
            DomainError::TerminalScope => "terminal",
            DomainError::ActiveWork(_) => "active_work",
            DomainError::DependencyCycle => "dependency_cycle",
            DomainError::ScopeMismatch(_) => "scope_mismatch",
            // 422 per plan/05; plan/07's API-02 table omits it — recorded in the step handoff.
            DomainError::GraphTooLarge { .. } => "graph_too_large",
            // 422 per plan/05 (mandatory fields + selected plan or memory over budget).
            DomainError::ContextTooLarge { .. } => "context_too_large",
            DomainError::InvalidState(_) => "invalid_state",
            DomainError::LeaseInvalid => "lease_invalid",
            DomainError::NotEligible(_) => "not_eligible",
            DomainError::ReviewerPolicy(_) => "reviewer_policy",
            DomainError::ProducerCannotReview => "producer_cannot_review",
            DomainError::SubmissionSuperseded(_) => "submission_superseded",
            DomainError::InvalidImport { .. } => "invalid_import",
            DomainError::InsufficientStorage => "insufficient_storage",
            DomainError::Storage(StorageError::Corrupt(_) | StorageError::Integrity(_)) => {
                "integrity_failure"
            }
            DomainError::Storage(err) if err.is_busy() => "storage_busy",
            DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(db)))
                if primary_code(db.as_ref()) == Some(SQLITE_FULL) =>
            {
                "insufficient_storage"
            }
            DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(db)))
                if matches!(
                    primary_code(db.as_ref()),
                    Some(SQLITE_CORRUPT | SQLITE_NOTADB)
                ) =>
            {
                "integrity_failure"
            }
            DomainError::Storage(_) => "internal_error",
        }
    }
}

impl StorageError {
    /// Retryable: the same request can succeed once the contention passes.
    pub(crate) fn is_busy(&self) -> bool {
        match self {
            // Every connection busy for the acquire timeout: like a locked database.
            StorageError::Sqlx(sqlx::Error::PoolTimedOut) => true,
            StorageError::Sqlx(sqlx::Error::Database(db)) => {
                primary_code(db.as_ref()) == Some(SQLITE_BUSY)
            }
            StorageError::WriteWaitTimedOut => true,
            _ => false,
        }
    }
}

const SQLITE_BUSY: i64 = 5;
const SQLITE_CORRUPT: i64 = 11;
const SQLITE_FULL: i64 = 13;
const SQLITE_NOTADB: i64 = 26;

// SqliteError::code() renders sqlite3_extended_errcode as a string (sqlx-sqlite 0.9);
// the primary result code is its low byte.
fn primary_code(db: &dyn sqlx::error::DatabaseError) -> Option<i64> {
    db.code()
        .as_deref()
        .and_then(|code| code.parse::<i64>().ok())
        .map(|extended| extended & 0xFF)
}

mod cause;

#[cfg(test)]
mod tests;
