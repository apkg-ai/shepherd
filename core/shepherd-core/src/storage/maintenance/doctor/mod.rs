//! `doctor` (plan/13): a read-only report on a stopped daemon's data
//! directory. It names what is wrong and what to do; it never repairs.

mod checks;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::{DB_FILE, LOCK_FILE, journal};
use crate::commands::IdentityPaths;
use crate::storage::integrity::{IntegrityIssue, PageCheck, inspect};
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
    let inspected = async {
        report.schema = Some(checks::schema(&pool, &mut report.issues).await?);
        report.storage = Some(checks::sizes(&pool, &db_path).await?);
        report
            .issues
            .extend(inspect(&mut *pool.acquire().await?, PageCheck::Full).await?);
        checks::credentials(&pool, &identity, &mut report.issues).await?;
        report.expired_claims = Some(checks::expired_claims(&pool, now).await?);
        Ok::<_, StorageError>(())
    }
    .await;
    pool.close().await;
    inspected?;
    Ok(report.finish())
}

#[cfg(test)]
mod tests;
