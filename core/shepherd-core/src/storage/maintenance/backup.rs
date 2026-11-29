use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use chrono::{SecondsFormat, Utc};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

use super::{
    BACKUP_FILES, BackupManifest, CREDENTIAL_FILES, DB_FILE, LOCK_FILE, MANIFEST_FILE,
    MANIFEST_VERSION, ManifestFile, create_dir_restricted, finish_interrupted_restore, parent_dir,
    sha256_file, sync_dir, write_file_restricted,
};
use crate::storage::{DaemonLock, StorageError, write_secret_file};

/// Writes an offline backup into the new directory `output`. The daemon must
/// be stopped; a failed backup leaves no partial output behind.
pub async fn backup(data_dir: &Path, output: &Path) -> Result<(), StorageError> {
    let lock = DaemonLock::acquire(&data_dir.join(LOCK_FILE))?;
    finish_interrupted_restore(data_dir, &lock)?;
    require_source_files(data_dir)?;
    if output.exists() {
        return Err(StorageError::InvalidManifest(format!(
            "backup directory {} already exists; choose a new location",
            output.display()
        )));
    }

    create_dir_restricted(output)?;
    let result = write_backup(data_dir, output).await;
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

async fn write_backup(data_dir: &Path, output: &Path) -> Result<(), StorageError> {
    snapshot_database(&data_dir.join(DB_FILE), &output.join(DB_FILE)).await?;
    for name in CREDENTIAL_FILES {
        write_secret_file(&output.join(name), &fs::read(data_dir.join(name))?)?;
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

// VACUUM INTO writes one consistent file with no WAL sidecars. It inherits
// the umask, but the 0700 output directory keeps other users out meanwhile.
async fn snapshot_database(source: &Path, target: &Path) -> Result<(), StorageError> {
    let target_str = target
        .to_str()
        .ok_or_else(|| StorageError::InvalidManifest("backup path is not valid UTF-8".into()))?;
    let mut conn = SqliteConnectOptions::new()
        .filename(source)
        .read_only(true)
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
