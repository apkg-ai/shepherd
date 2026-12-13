//! `doctor` (plan/13): a read-only report on a stopped daemon's data
//! directory. It names what is wrong and what to do; it never repairs.

mod checks;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::{DB_FILE, LOCK_FILE, journal};
use crate::commands::IdentityPaths;
use crate::error::DomainError;
use crate::storage::integrity::{IntegrityIssue, PageCheck, RESTORE, inspect};
use crate::storage::{APPLICATION_ID, DaemonLock, HeaderProbe, StorageError, probe_header};

#[derive(Debug, Serialize)]
pub struct DoctorReport {
    pub status: &'static str,
    pub paths: Paths,
    pub schema: Option<checks::Schema>,
    pub storage: Option<checks::Sizes>,
    pub expired_claims: Option<checks::ExpiredClaims>,
    pub issues: Vec<IntegrityIssue>,
}

/// Resolved, nonsecret locations (plan/13).
#[derive(Debug, Serialize)]
pub struct Paths {
    pub data_dir: String,
    pub database: String,
    pub owner_token: String,
    pub replay_key: String,
    pub daemon_lock: String,
}

impl DoctorReport {
    pub fn passed(&self) -> bool {
        self.issues.is_empty()
    }

    fn finish(mut self) -> Self {
        self.status = if self.passed() { "pass" } else { "fail" };
        self
    }
}

/// Inspects `data_dir` under the daemon lock, opening the database read-only.
/// A held lock is an error: a running daemon owns the files.
pub async fn doctor(data_dir: &Path, now: DateTime<Utc>) -> Result<DoctorReport, StorageError> {
    let identity = IdentityPaths::new(data_dir);
    let db_path = data_dir.join(DB_FILE);
    let mut report = DoctorReport {
        status: "pass",
        paths: Paths {
            data_dir: data_dir.display().to_string(),
            database: db_path.display().to_string(),
            owner_token: identity.owner_token().display().to_string(),
            replay_key: identity.replay_key().display().to_string(),
            daemon_lock: identity.daemon_lock().display().to_string(),
        },
        schema: None,
        storage: None,
        expired_claims: None,
        issues: Vec::new(),
    };
    let mode = match std::fs::metadata(data_dir) {
        Ok(meta) => meta.permissions().mode(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            report.issues.push(checks::issue(
                "data_dir",
                "does not exist".into(),
                "pass the data directory the daemon uses with --data-dir",
            ));
            return Ok(report.finish());
        }
        Err(err) => return Err(err.into()),
    };
    let _lock = DaemonLock::acquire(&data_dir.join(LOCK_FILE))?;
    if mode & 0o077 != 0 {
        report.issues.push(checks::issue(
            "data_dir",
            format!("is reachable by group or others (mode {:o})", mode & 0o777),
            "run `chmod 700` on it once you have checked its contents",
        ));
    }
    if journal::restore_pending(data_dir) {
        report.issues.push(checks::issue(
            "restore",
            "a restore stopped mid-swap".into(),
            "run `shepherd-server serve`, `backup` or `restore` to finish it",
        ));
    }
    match probe_header(&db_path)? {
        HeaderProbe::Sqlite { application_id } if application_id == APPLICATION_ID => {}
        HeaderProbe::Missing | HeaderProbe::Empty => {
            report.issues.push(checks::issue(
                "database",
                "does not exist yet".into(),
                "start the daemon to create it, or restore a backup",
            ));
            return Ok(report.finish());
        }
        HeaderProbe::NotSqlite | HeaderProbe::Sqlite { .. } => {
            report.issues.push(checks::issue(
                "database",
                "is not a Shepherd v1 database".into(),
                "point --data-dir at a v1 data directory, or restore a backup",
            ));
            return Ok(report.finish());
        }
    }

    // Read-only: no migration, checkpoint or repair. Without a WAL the main
    // file is the whole database and the lock rules out a writer, so it
    // opens immutable and leaves no -wal/-shm sidecars behind.
    let mut wal = db_path.as_os_str().to_owned();
    wal.push("-wal");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&db_path)
                .read_only(true)
                .immutable(!Path::new(&wal).exists()),
        )
        .await?;
    let inspected = inspect_database(&pool, &db_path, &identity, now, &mut report).await;
    pool.close().await;
    inspected?;
    Ok(report.finish())
}

/// Pages first: tables cannot be read reliably through damaged ones, so then
/// only the credential files are checked.
async fn inspect_database(
    pool: &SqlitePool,
    db_path: &Path,
    identity: &IdentityPaths,
    now: DateTime<Utc>,
    report: &mut DoctorReport,
) -> Result<(), StorageError> {
    let issues = &mut report.issues;
    report.storage = readable(issues, "storage", checks::sizes(pool, db_path)).await?;
    if !pages_intact(pool, issues).await? {
        issues.extend(checks::credential_files(identity));
        return Ok(());
    }
    if let Some((schema, found)) = readable(issues, "schema", checks::schema(pool)).await? {
        report.schema = Some(schema);
        issues.extend(found);
    }
    // Separate sections: one failing must not drop the other's finding.
    match readable(issues, "owner_token", checks::owner_token(pool, identity)).await? {
        Some(found) => issues.extend(found),
        None => issues.extend(checks::owner_token_file(identity)),
    }
    if let Some(found) = readable(issues, "replay_key", checks::replay_key(pool, identity)).await? {
        issues.extend(found);
    }
    report.expired_claims = readable(issues, "claims", checks::expired_claims(pool, now)).await?;
    Ok(())
}

async fn pages_intact(
    pool: &SqlitePool,
    issues: &mut Vec<IntegrityIssue>,
) -> Result<bool, StorageError> {
    let integrity = async { inspect(&mut *pool.acquire().await?, PageCheck::Full).await };
    let Some(found) = readable(issues, "integrity", integrity).await? else {
        return Ok(false);
    };
    let intact = !found.iter().any(|issue| issue.check == "page_check");
    issues.extend(found);
    Ok(intact)
}

/// A part that cannot be read becomes a finding, so a damaged database still
/// gets its report. A busy database aborts instead: a rerun can succeed.
async fn readable<T>(
    issues: &mut Vec<IntegrityIssue>,
    check: &'static str,
    read: impl Future<Output = Result<T, StorageError>>,
) -> Result<Option<T>, StorageError> {
    match read.await {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.is_busy() => Err(err),
        Err(err) => {
            let cause = DomainError::Storage(err).log_cause().unwrap_or_default();
            let detail = format!("could not be read: {cause}");
            issues.push(checks::issue(check, detail, RESTORE));
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests;
