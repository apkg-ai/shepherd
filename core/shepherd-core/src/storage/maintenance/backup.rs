use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use chrono::{SecondsFormat, Utc};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

use super::doctor::{owner_token_problem, replay_key_problem};
use super::{
    BACKUP_FILES, BackupManifest, CREDENTIAL_FILES, DB_FILE, LOCK_FILE, MANIFEST_FILE,
    MANIFEST_VERSION, ManifestFile, create_dir_restricted, finish_interrupted_restore, parent_dir,
    sha256_file, sync_dir, write_file_restricted,
};
use crate::storage::{BUSY_TIMEOUT, DaemonLock, StorageError, read_only_pool, write_secret_file};

/// Writes a backup into `output`, whether the daemon is stopped or running; a failed backup leaves no partial output.
pub async fn backup(data_dir: &Path, output: &Path) -> Result<(), StorageError> {
    match DaemonLock::acquire(&data_dir.join(LOCK_FILE)) {
        Ok(lock) => {
            finish_interrupted_restore(data_dir, &lock)?;
            run_backup(data_dir, output, false).await
        }
        // The running daemon owns the journal; the online path must not touch it.
        Err(StorageError::DaemonLocked { .. }) => run_backup(data_dir, output, true).await,
        Err(err) => Err(err),
    }
}

async fn run_backup(data_dir: &Path, output: &Path, online: bool) -> Result<(), StorageError> {
    require_source_files(data_dir)?;
    if output.exists() {
        return Err(StorageError::InvalidManifest(format!(
            "backup directory {} already exists; choose a new location",
            output.display()
        )));
    }

    create_dir_restricted(output)?;
    let result = write_backup(data_dir, output, online).await;
    if result.is_err() {
        let _ = fs::remove_dir_all(output);
    }
    result
}

// A backup without both credentials restores into a different identity:
// a new owner on boot, and replay keys that no longer open stored responses.
fn require_source_files(data_dir: &Path) -> Result<(), StorageError> {
    let db = data_dir.join(DB_FILE);
    if !db.exists() {
        return Err(StorageError::InvalidManifest(format!(
            "no database found at {}",
            db.display()
        )));
    }
    for name in CREDENTIAL_FILES {
        let path = data_dir.join(name);
        if !path.exists() {
            return Err(StorageError::CredentialFile(format!(
                "{} is missing, so a backup could not restore this install; \
                 restore it from an earlier backup first",
                path.display()
            )));
        }
    }
    Ok(())
}

async fn write_backup(data_dir: &Path, output: &Path, online: bool) -> Result<(), StorageError> {
    snapshot_database(&data_dir.join(DB_FILE), &output.join(DB_FILE)).await?;
    for name in CREDENTIAL_FILES {
        write_secret_file(&output.join(name), &fs::read(data_dir.join(name))?)?;
    }
    // Before the manifest: if cleanup fails, restore still refuses what is left.
    if online {
        verify_copied_credentials(output).await?;
    }

    // Digests only: the manifest never carries credential contents.
    let files = BACKUP_FILES
        .iter()
        .map(|name| {
            Ok(ManifestFile {
                name: name.to_string(),
                sha256: sha256_file(&output.join(name))?,
            })
        })
        .collect::<Result<_, StorageError>>()?;
    let manifest = BackupManifest {
        version: MANIFEST_VERSION.to_string(),
        created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        files,
    };
    let json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| StorageError::InvalidManifest(e.to_string()))?;
    write_file_restricted(&output.join(MANIFEST_FILE), &json)?;

    sync_dir(output)?;
    sync_dir(parent_dir(output))
}

// A daemon restart mid-backup can pair the snapshot with newer credentials; verify both files against the snapshot.
async fn verify_copied_credentials(output: &Path) -> Result<(), StorageError> {
    let [token_name, key_name] = CREDENTIAL_FILES;
    let pool = read_only_pool(&output.join(DB_FILE), 1).await?;
    let verified = async {
        if let Some(problem) = owner_token_problem(&pool, &output.join(token_name)).await? {
            return Err(StorageError::CredentialsChangedDuringBackup(problem));
        }
        if let Some(issue) = replay_key_problem(&pool, &output.join(key_name)).await? {
            return Err(StorageError::CredentialsChangedDuringBackup(issue.detail));
        }
        Ok(())
    }
    .await;
    pool.close().await;
    verified
}

// VACUUM INTO writes one consistent file; the source can have a live WAL, so never immutable and wait out checkpoints with the busy timeout.
async fn snapshot_database(source: &Path, target: &Path) -> Result<(), StorageError> {
    let target_str = target
        .to_str()
        .ok_or_else(|| StorageError::InvalidManifest("backup path is not valid UTF-8".into()))?;
    let mut conn = SqliteConnectOptions::new()
        .filename(source)
        .read_only(true)
        .busy_timeout(BUSY_TIMEOUT)
        .connect()
        .await?;
    let vacuumed = sqlx::query("VACUUM INTO ?1")
        .bind(target_str)
        .execute(&mut conn)
        .await;
    conn.close().await.ok();
    vacuumed?;
    fs::set_permissions(target, Permissions::from_mode(0o600))?;
    Ok(())
}
