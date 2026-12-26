//! Backup, online or offline, and offline restore of a data directory (plan/13).

mod backup;
mod doctor;
mod journal;
mod restore;
#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::StorageError;

pub use backup::backup;
pub use doctor::{DoctorReport, doctor};
pub use journal::finish_interrupted_restore;
pub use restore::restore;

const MANIFEST_FILE: &str = "manifest.json";
const MANIFEST_VERSION: &str = "1";
const DB_FILE: &str = "shepherd.db";
const LOCK_FILE: &str = "daemon.lock";
const CREDENTIAL_FILES: [&str; 2] = ["owner-token", "replay-key"];
/// A backup holds exactly these files. Manifest names outside this list are
/// rejected before any file I/O, which also rules out path traversal.
const BACKUP_FILES: [&str; 3] = [DB_FILE, CREDENTIAL_FILES[0], CREDENTIAL_FILES[1]];

#[derive(Serialize, Deserialize, Clone)]
pub struct BackupManifest {
    pub version: String,
    pub created_at: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ManifestFile {
    pub name: String,
    pub sha256: String,
}

fn sha256_file(path: &Path) -> Result<String, StorageError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Created with mode 0700 in one call, so there is no window with wider access.
fn create_dir_restricted(path: &Path) -> Result<(), StorageError> {
    fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}

fn write_file_restricted(path: &Path, content: &[u8]) -> Result<(), StorageError> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(content)?;
    file.sync_all()?;
    Ok(())
}

fn sync_dir(path: &Path) -> Result<(), StorageError> {
    File::open(path)?.sync_all()?;
    Ok(())
}

/// The directory holding `path`; a bare relative name lives in `.`.
fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn random_suffix() -> String {
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).expect("system RNG is available");
    format!("{:016x}", u64::from_be_bytes(nonce))
}
