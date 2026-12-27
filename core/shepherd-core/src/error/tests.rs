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
    let exhausted = DomainError::Storage(StorageError::Sqlx(sqlx::Error::PoolTimedOut));
    assert_eq!(exhausted.code(), "storage_busy");
}

#[test]
fn write_wait_timeout_is_a_retryable_busy() {
    let err = DomainError::Storage(StorageError::WriteWaitTimedOut);
    assert_eq!(err.code(), "storage_busy");
    assert_eq!(
        err.log_cause().unwrap(),
        "timed out waiting for the write lock"
    );
}

#[test]
fn damaged_pages_read_as_integrity_failures() {
    // SQLITE_CORRUPT (11), its extended form, and SQLITE_NOTADB (26).
    for code in ["11", "267", "26"] {
        let err = DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(Box::new(
            FakeDatabaseError(code),
        ))));
        assert_eq!(err.code(), "integrity_failure", "code {code}");
    }
}

#[test]
fn log_causes_keep_sqlite_detail_and_drop_stored_values() {
    let locked = DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(Box::new(
        FakeDatabaseError("5"),
    ))));
    assert_eq!(locked.log_cause().unwrap(), "sqlite 5: 5");
    let corrupt = DomainError::Storage(StorageError::Corrupt(
        "invalid type: string \"canary-content\"".into(),
    ));
    assert_eq!(corrupt.log_cause().unwrap(), "corrupt stored value");
    let integrity = DomainError::Storage(StorageError::Integrity("goals g1".into()));
    assert!(integrity.log_cause().unwrap().contains("goals g1"));
    assert_eq!(DomainError::NotFound.log_cause(), None);
}

#[test]
fn import_failures_have_their_own_codes() {
    let invalid = DomainError::InvalidImport {
        pointer: "/tasks/3/epic_id".into(),
        message: "references an unknown epic".into(),
    };
    assert_eq!(invalid.code(), "invalid_import");
    assert_eq!(
        DomainError::InsufficientStorage.code(),
        "insufficient_storage"
    );
    // SQLITE_FULL (13) and its extended forms mean the disk filled mid-write.
    for extended in ["13", "269"] {
        let err = DomainError::Storage(StorageError::Sqlx(sqlx::Error::Database(Box::new(
            FakeDatabaseError(extended),
        ))));
        assert_eq!(
            err.code(),
            "insufficient_storage",
            "extended code {extended}"
        );
    }
}
