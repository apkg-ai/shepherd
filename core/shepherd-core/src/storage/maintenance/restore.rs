use std::collections::HashSet;
use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqliteConnection};

use super::journal::RestoreJournal;
use super::{
    BACKUP_FILES, BackupManifest, DB_FILE, LOCK_FILE, MANIFEST_FILE, MANIFEST_VERSION,
    ManifestFile, create_dir_restricted, finish_interrupted_restore, sha256_file, sync_dir,
};
use crate::storage::integrity::{PageCheck, check_database};
use crate::storage::{
    APPLICATION_ID, DaemonLock, EXPORT_VERSION, SCHEMA_VERSION, StorageError,
    verify_secret_file_mode, write_secret_file,
};

/// Replaces a stopped daemon's live files with a verified backup and returns
/// the recovery directory, relative to `data_dir`, holding the previous files.
pub async fn restore(data_dir: &Path, from: &Path) -> Result<String, StorageError> {
    let lock = DaemonLock::acquire(&data_dir.join(LOCK_FILE))?;
    finish_interrupted_restore(data_dir, &lock)?;
    let journal = prepare(data_dir, from).await?;
    journal
        .complete(data_dir)
        .map_err(|err| journal.incomplete(err))?;
    Ok(journal.recovery)
}

/// Stages and verifies the backup inside `data_dir`, then records the
/// journal. Verification runs on the staged copy, so the checked bytes are
/// the installed bytes. No live file has moved when this returns.
pub(super) async fn prepare(data_dir: &Path, from: &Path) -> Result<RestoreJournal, StorageError> {
    let manifest = read_manifest(from)?;
    let journal = RestoreJournal::generate();
    let staging = data_dir.join(&journal.staging);
    create_dir_restricted(&staging)?;
    let prepared = match stage(from, &staging, &manifest).await {
        Ok(()) => journal.record(data_dir),
        Err(err) => Err(err),
    };
    if let Err(err) = prepared {
        journal.discard(data_dir);
        return Err(err);
    }
    Ok(journal)
}

fn read_manifest(from: &Path) -> Result<BackupManifest, StorageError> {
    let path = from.join(MANIFEST_FILE);
    let bytes = fs::read(&path).map_err(|e| {
        StorageError::InvalidManifest(format!("cannot read {}: {e}", path.display()))
    })?;
    let manifest: BackupManifest =
        serde_json::from_slice(&bytes).map_err(|e| StorageError::InvalidManifest(e.to_string()))?;
    if manifest.version != MANIFEST_VERSION {
        return Err(StorageError::InvalidManifest(format!(
            "unsupported manifest version: {}",
            manifest.version
        )));
    }
    validate_manifest_names(&manifest)?;
    Ok(manifest)
}

// A partial manifest would move a live file to recovery and never replace
// it: a missing database boots empty, a missing credential a new identity.
fn validate_manifest_names(manifest: &BackupManifest) -> Result<(), StorageError> {
    let mut seen = HashSet::new();
    for entry in &manifest.files {
        if !BACKUP_FILES.contains(&entry.name.as_str()) {
            return Err(StorageError::InvalidManifest(format!(
                "unexpected file in manifest: {:?}",
                entry.name
            )));
        }
        if !seen.insert(entry.name.as_str()) {
            return Err(StorageError::InvalidManifest(format!(
                "duplicate manifest entry: {:?}",
                entry.name
            )));
        }
    }
    if let Some(missing) = BACKUP_FILES.iter().find(|name| !seen.contains(*name)) {
        return Err(StorageError::InvalidManifest(format!(
            "manifest must list {missing}"
        )));
    }
    Ok(())
}

async fn stage(from: &Path, staging: &Path, manifest: &BackupManifest) -> Result<(), StorageError> {
    for entry in &manifest.files {
        let source = from.join(&entry.name);
        if !source.exists() {
            return Err(StorageError::InvalidManifest(format!(
                "backup is missing {}, which its manifest lists",
                entry.name
            )));
        }
        let staged = staging.join(&entry.name);
        if entry.name == DB_FILE {
            // Streams instead of reading the database into memory.
            fs::copy(&source, &staged)?;
            fs::set_permissions(&staged, Permissions::from_mode(0o600))?;
            File::open(&staged)?.sync_all()?;
        } else {
            verify_secret_file_mode(&source)?;
            write_secret_file(&staged, &fs::read(&source)?)?;
        }
        verify_checksum(&staged, entry)?;
    }
    verify_database(&staging.join(DB_FILE)).await?;
    sync_dir(staging)
}

fn verify_checksum(path: &Path, entry: &ManifestFile) -> Result<(), StorageError> {
    let actual = sha256_file(path)?;
    if actual != entry.sha256 {
        return Err(StorageError::ChecksumMismatch {
            file: entry.name.clone(),
            expected: entry.sha256.clone(),
            actual,
        });
    }
    Ok(())
}

async fn verify_database(path: &Path) -> Result<(), StorageError> {
    let mut conn = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await?;
    let verified = verify_open_database(&mut conn).await;
    conn.close().await.ok();
    verified
}

async fn verify_open_database(conn: &mut SqliteConnection) -> Result<(), StorageError> {
    let application_id: i64 = sqlx::query_scalar("PRAGMA application_id")
        .fetch_one(&mut *conn)
        .await?;
    let (version, export_version): (i64, String) =
        sqlx::query_as("SELECT version, export_version FROM schema_meta")
            .fetch_one(&mut *conn)
            .await?;
    if application_id != APPLICATION_ID
        || version != SCHEMA_VERSION
        || export_version != EXPORT_VERSION
    {
        return Err(StorageError::SchemaMismatch {
            version,
            export_version,
        });
    }
    check_database(conn, PageCheck::Full).await
}
