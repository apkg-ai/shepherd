use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::commands::{IdentityPaths, live_owner_credential};
use crate::error::DomainError;
use crate::model::{SecretString, digest_matches, token_digest};
use crate::storage::integrity::{IntegrityIssue, RESTORE, replay_key_issue};
use crate::storage::rows::format_ts;
use crate::storage::{
    AesGcmCodec, EXPORT_VERSION, FileReplayKeyProvider, SCHEMA_VERSION, StorageError, migrator,
    verify_secret_file_mode,
};

const REISSUE: &str =
    "run `shepherd-server serve --reissue-owner-token` to rotate the owner credential";
const RESTORE_KEY: &str = "restore the replay-key that belongs to this database from its backup";
const CHMOD_KEY: &str = "run `chmod 600` on the replay-key file";

pub(super) fn issue(check: &'static str, detail: String, action: &'static str) -> IntegrityIssue {
    IntegrityIssue {
        check,
        table: None,
        id: None,
        detail,
        action,
    }
}

#[derive(Debug, Serialize)]
pub struct Schema {
    pub application_id: i64,
    pub version: Option<i64>,
    pub export_version: Option<String>,
    pub migrations_applied: usize,
    pub migrations_known: usize,
    /// Known to this binary but not applied yet; the next start applies them.
    pub migrations_pending: Vec<i64>,
}

pub(super) async fn schema(
    pool: &SqlitePool,
) -> Result<(Schema, Vec<IntegrityIssue>), StorageError> {
    let mut issues = Vec::new();
    let application_id: i64 = sqlx::query_scalar("PRAGMA application_id")
        .fetch_one(pool)
        .await?;
    let meta: Option<(i64, String)> =
        sqlx::query_as("SELECT version, export_version FROM schema_meta LIMIT 1")
            .fetch_optional(pool)
            .await?;
    if meta.as_ref() != Some(&(SCHEMA_VERSION, EXPORT_VERSION.to_string())) {
        issues.push(issue(
            "schema",
            format!(
                "names {meta:?}; this binary serves version {SCHEMA_VERSION}, export {EXPORT_VERSION}"
            ),
            "run the shepherd-server release that created this database",
        ));
    }
    let applied: Vec<(i64, bool, Vec<u8>)> =
        sqlx::query_as("SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await?;
    let migrator = migrator();
    for (version, success, checksum) in &applied {
        let known = migrator.iter().find(|known| known.version == *version);
        let problem = match known {
            None => "was applied by a newer shepherd-server",
            Some(_) if !success => "did not finish",
            Some(known) if known.checksum.as_ref() != checksum.as_slice() => {
                "differs from the one this binary ships"
            }
            Some(_) => continue,
        };
        issues.push(issue("migration", format!("{version} {problem}"), RESTORE));
    }
    let pending = migrator
        .iter()
        .map(|known| known.version)
        .filter(|version| !applied.iter().any(|(applied, ..)| applied == version))
        .collect();
    let schema = Schema {
        application_id,
        version: meta.as_ref().map(|(version, _)| *version),
        export_version: meta.map(|(_, export)| export),
        migrations_applied: applied.len(),
        migrations_known: migrator.iter().count(),
        migrations_pending: pending,
    };
    Ok((schema, issues))
}

#[derive(Debug, Serialize)]
pub struct Sizes {
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub page_size: i64,
    pub page_count: i64,
    /// Pages a VACUUM would return to the file system.
    pub freelist_pages: i64,
}

pub(super) async fn sizes(pool: &SqlitePool, db_path: &Path) -> Result<Sizes, StorageError> {
    let bytes = |path: &Path| std::fs::metadata(path).map_or(0, |meta| meta.len());
    let mut wal = db_path.as_os_str().to_owned();
    wal.push("-wal");
    let pragma = async |sql: &'static str| -> Result<i64, StorageError> {
        Ok(sqlx::query_scalar(sql).fetch_one(pool).await?)
    };
    Ok(Sizes {
        database_bytes: bytes(db_path),
        wal_bytes: bytes(Path::new(&wal)),
        page_size: pragma("PRAGMA page_size").await?,
        page_count: pragma("PRAGMA page_count").await?,
        freelist_pages: pragma("PRAGMA freelist_count").await?,
    })
}

/// Checked the way startup reads the token: compared, never reported.
pub(super) async fn owner_token(
    pool: &SqlitePool,
    identity: &IdentityPaths,
) -> Result<Option<IntegrityIssue>, StorageError> {
    let problem = owner_token_problem(pool, &identity.owner_token()).await?;
    Ok(problem.map(|problem| issue("owner_token", problem, REISSUE)))
}

/// The token file alone, for when the credential rows cannot be read: whether
/// a missing token matters, and whether it matches, need them.
pub(super) fn owner_token_file(identity: &IdentityPaths) -> Option<IntegrityIssue> {
    let token_path = identity.owner_token();
    if !token_path.exists() {
        return None;
    }
    let problem = read_owner_token(&token_path).err()?;
    Some(issue("owner_token", problem, REISSUE))
}

/// The file first, so a failure reading the stored records leaves it checked.
pub(super) async fn replay_key(
    pool: &SqlitePool,
    identity: &IdentityPaths,
) -> Result<Option<IntegrityIssue>, StorageError> {
    replay_key_problem(pool, &identity.replay_key()).await
}

/// The replay-key check against an explicit key file, for callers outside the data directory.
pub(in crate::storage::maintenance) async fn replay_key_problem(
    pool: &SqlitePool,
    key_path: &Path,
) -> Result<Option<IntegrityIssue>, StorageError> {
    match replay_key_file(key_path) {
        Ok(provider) => {
            let codec = AesGcmCodec::new(Arc::new(provider));
            replay_key_issue(&mut *pool.acquire().await?, &codec).await
        }
        Err(problem) => Ok(Some(problem)),
    }
}

/// The credential files alone, for when no table can be read.
pub(super) fn credential_files(identity: &IdentityPaths) -> Vec<IntegrityIssue> {
    let key = replay_key_file(&identity.replay_key()).err();
    owner_token_file(identity).into_iter().chain(key).collect()
}

fn replay_key_file(key_path: &Path) -> Result<FileReplayKeyProvider, IntegrityIssue> {
    if !key_path.exists() {
        let missing = format!("{} is missing", key_path.display());
        return Err(issue("replay_key", missing, RESTORE_KEY));
    }
    if let Err(StorageError::CredentialFile(problem)) = verify_secret_file_mode(key_path) {
        return Err(issue("replay_key", problem, CHMOD_KEY));
    }
    FileReplayKeyProvider::load(key_path).map_err(|err| {
        let problem = match err {
            StorageError::CredentialFile(problem) => problem,
            StorageError::Io(err) => unreadable(key_path, &err),
            other => other.to_string(),
        };
        issue("replay_key", problem, RESTORE_KEY)
    })
}

pub(in crate::storage::maintenance) async fn owner_token_problem(
    pool: &SqlitePool,
    token_path: &Path,
) -> Result<Option<String>, StorageError> {
    let stored = live_owner_credential(pool).await.map_err(|err| match err {
        DomainError::Storage(err) => err,
        other => StorageError::Corrupt(other.to_string()),
    })?;
    let Some((_, stored_hash)) = stored else {
        let owners: i64 =
            sqlx::query_scalar("SELECT count(*) FROM actors WHERE kind = 'human' AND revoked = 0")
                .fetch_one(pool)
                .await?;
        return Ok((owners > 0).then(|| "every owner credential is revoked".to_string()));
    };
    if !token_path.exists() {
        return Ok(Some(format!(
            "{} is missing while an owner credential exists",
            token_path.display()
        )));
    }
    let token = match read_owner_token(token_path) {
        Ok(token) => token,
        Err(problem) => return Ok(Some(problem)),
    };
    if digest_matches(&token_digest(&token), &stored_hash) {
        return Ok(None);
    }
    Ok(Some(format!(
        "{} does not match the stored owner credential",
        token_path.display()
    )))
}

fn read_owner_token(token_path: &Path) -> Result<SecretString, String> {
    if let Err(StorageError::CredentialFile(problem)) = verify_secret_file_mode(token_path) {
        return Err(problem);
    }
    match std::fs::read(token_path).map(String::from_utf8) {
        Ok(Ok(contents)) => Ok(SecretString::new(contents.trim_end().to_string())),
        Ok(Err(_)) => Err(format!("{} is not text", token_path.display())),
        Err(err) => Err(unreadable(token_path, &err)),
    }
}

fn unreadable(path: &Path, err: &std::io::Error) -> String {
    format!("{} cannot be read ({:?})", path.display(), err.kind())
}

#[derive(Debug, Serialize)]
pub struct ExpiredClaims {
    pub count: i64,
    /// The first 100 by expiry; the next start's sweeper closes them all.
    pub claims: Vec<ExpiredClaim>,
}

#[derive(Debug, Serialize)]
pub struct ExpiredClaim {
    pub id: String,
    pub task_id: String,
    pub project_id: String,
    pub expires_at: String,
}

pub(super) async fn expired_claims(
    pool: &SqlitePool,
    now: DateTime<Utc>,
) -> Result<ExpiredClaims, StorageError> {
    // Project from the task: claims.project_id arrives in a later migration.
    let rows: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT c.id, c.task_id, t.project_id, c.expires_at, count(*) OVER () \
         FROM claims c JOIN tasks t ON t.id = c.task_id \
         WHERE c.status = 'active' AND c.expires_at <= ?1 ORDER BY c.expires_at LIMIT 100",
    )
    .bind(format_ts(&now))
    .fetch_all(pool)
    .await?;
    Ok(ExpiredClaims {
        count: rows.first().map_or(0, |row| row.4),
        claims: rows
            .into_iter()
            .map(|(id, task_id, project_id, expires_at, _)| ExpiredClaim {
                id,
                task_id,
                project_id,
                expires_at,
            })
            .collect(),
    })
}
