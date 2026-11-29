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
    #[error("context exceeds the response budget; fetch the plan via {continuation}")]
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
            // 422 per plan/05 (mandatory fields + selected plan over budget).
            DomainError::ContextTooLarge { .. } => "context_too_large",
            DomainError::InvalidState(_) => "invalid_state",
            DomainError::LeaseInvalid => "lease_invalid",
            DomainError::NotEligible(_) => "not_eligible",
            DomainError::ReviewerPolicy(_) => "reviewer_policy",
            DomainError::ProducerCannotReview => "producer_cannot_review",
            DomainError::SubmissionSuperseded(_) => "submission_superseded",
            DomainError::Storage(StorageError::Corrupt(_) | StorageError::Integrity(_)) => {
                "integrity_failure"
            }
            // SQLITE_BUSY arrives as the low byte of the sqlite extended code.
            DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(db)))
                if is_sqlite_busy(db.as_ref()) =>
            {
                "storage_busy"
            }
            DomainError::Storage(_) => "internal_error",
        }
    }
}

const SQLITE_BUSY: i64 = 5;

// SqliteError::code() renders sqlite3_extended_errcode as a string (sqlx-sqlite 0.9).
fn is_sqlite_busy(db: &dyn sqlx::error::DatabaseError) -> bool {
    db.code()
        .as_deref()
        .and_then(|code| code.parse::<i64>().ok())
        .is_some_and(|extended| extended & 0xFF == SQLITE_BUSY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable_problem_identifiers() {
        assert_eq!(DomainError::NotFound.code(), "not_found");
        assert_eq!(DomainError::Unauthenticated.code(), "unauthenticated");
        assert_eq!(DomainError::Forbidden("agent".into()).code(), "forbidden");
        assert_eq!(
            DomainError::IdempotencyConflict.code(),
            "idempotency_conflict"
        );
        assert_eq!(
            DomainError::RevisionConflict {
                expected: 2,
                actual: 1
            }
            .code(),
            "revision_conflict"
        );
        assert_eq!(
            DomainError::PreconditionRequired.code(),
            "precondition_required"
        );
        assert_eq!(
            DomainError::Validation {
                field: "name",
                message: "blank".into()
            }
            .code(),
            "validation_error"
        );
        assert_eq!(
            DomainError::InvalidCursor("mangled".into()).code(),
            "invalid_cursor"
        );
        assert_eq!(DomainError::ArchivedScope.code(), "terminal");
        assert_eq!(DomainError::TerminalScope.code(), "terminal");
        assert_eq!(
            DomainError::ActiveWork("claimed".into()).code(),
            "active_work"
        );
        assert_eq!(DomainError::DependencyCycle.code(), "dependency_cycle");
        assert_eq!(
            DomainError::ScopeMismatch("cross-goal".into()).code(),
            "scope_mismatch"
        );
        assert_eq!(
            DomainError::GraphTooLarge {
                nodes: 2001,
                dependencies: 0
            }
            .code(),
            "graph_too_large"
        );
        assert_eq!(
            DomainError::ContextTooLarge {
                continuation: "/api/v1/projects/p/document-revisions/r".into()
            }
            .code(),
            "context_too_large"
        );
        assert_eq!(
            DomainError::InvalidState("wrong".into()).code(),
            "invalid_state"
        );
        assert_eq!(DomainError::LeaseInvalid.code(), "lease_invalid");
        assert_eq!(
            DomainError::NotEligible("claimed".into()).code(),
            "not_eligible"
        );
        assert_eq!(
            DomainError::ReviewerPolicy("human".into()).code(),
            "reviewer_policy"
        );
        assert_eq!(
            DomainError::ProducerCannotReview.code(),
            "producer_cannot_review"
        );
        assert_eq!(
            DomainError::SubmissionSuperseded("decided".into()).code(),
            "submission_superseded"
        );
    }

    #[test]
    fn storage_errors_convert_transparently() {
        let err = DomainError::from(StorageError::Corrupt("bad row".into()));
        assert!(matches!(
            err,
            DomainError::Storage(StorageError::Corrupt(_))
        ));
        assert_eq!(err.code(), "integrity_failure");
    }

    #[test]
    fn storage_wire_codes_follow_plan_seven() {
        assert_eq!(
            DomainError::Storage(StorageError::MvpDatabase {
                path: "mvp/shepherd.db".into()
            })
            .code(),
            "internal_error"
        );
        assert_eq!(
            DomainError::Storage(StorageError::Codec("boom".into())).code(),
            "internal_error"
        );
    }

    // SqliteError has no public constructor; the fake carries just the code string.
    struct FakeDatabaseError(&'static str);

    impl std::fmt::Debug for FakeDatabaseError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::fmt::Display for FakeDatabaseError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for FakeDatabaseError {}

    impl sqlx::error::DatabaseError for FakeDatabaseError {
        fn message(&self) -> &str {
            self.0
        }

        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(self.0.into())
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }

        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }
    }

    #[test]
    fn busy_sqlite_codes_map_to_storage_busy() {
        for extended in ["5", "517"] {
            let err = DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(Box::new(
                FakeDatabaseError(extended),
            ))));
            assert_eq!(err.code(), "storage_busy", "extended code {extended}");
        }
        for other in ["6", "1", "not numeric"] {
            let err = DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(Box::new(
                FakeDatabaseError(other),
            ))));
            assert_eq!(err.code(), "internal_error", "code {other}");
        }
        let non_database = DomainError::Storage(StorageError::Sqlx(sqlx::Error::RowNotFound));
        assert_eq!(non_database.code(), "internal_error");
    }
}
