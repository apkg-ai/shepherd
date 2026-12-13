use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::{BACKUP_FILES, DB_FILE, create_dir_restricted, random_suffix, sync_dir};
use crate::storage::{DaemonLock, StorageError, write_secret_file};

const JOURNAL_FILE: &str = "restore-journal.json";
const STAGING_PREFIX: &str = ".restore-staging-";
const RECOVERY_PREFIX: &str = "recovery-";
// WAL sidecars belong to the database beside them, so they retire with it.
const DB_WITH_SIDECARS: [&str; 3] = [DB_FILE, "shepherd.db-wal", "shepherd.db-shm"];

/// A recorded swap: verified files wait in `staging`, and the live files they
/// replace move to `recovery`. Both names are relative to the data directory.
#[derive(Serialize, Deserialize)]
pub(super) struct RestoreJournal {
    pub(super) staging: String,
    pub(super) recovery: String,
}

/// Finishes a restore that stopped mid-swap. Every entry point calls it under
/// the daemon lock before reading the data directory, so a half-swapped
/// directory is never served or mistaken for a fresh install.
pub fn finish_interrupted_restore(
    data_dir: &Path,
    _lock: &DaemonLock,
) -> Result<Option<String>, StorageError> {
    let Some(journal) = RestoreJournal::load(data_dir)? else {
        return Ok(None);
    };
    journal
        .complete(data_dir)
        .map_err(|err| journal.incomplete(err))?;
    Ok(Some(journal.recovery))
}

/// Whether a restore stopped mid-swap; doctor reports it and leaves it be.
pub(super) fn restore_pending(data_dir: &Path) -> bool {
    data_dir.join(JOURNAL_FILE).exists()
}

impl RestoreJournal {
    pub(super) fn generate() -> Self {
        let suffix = random_suffix();
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        Self {
            staging: format!("{STAGING_PREFIX}{suffix}"),
            recovery: format!("{RECOVERY_PREFIX}{stamp}-{suffix}"),
        }
    }

    fn load(data_dir: &Path) -> Result<Option<Self>, StorageError> {
        let path = data_dir.join(JOURNAL_FILE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let corrupt = |problem: String| {
            StorageError::Corrupt(format!("restore journal {}: {problem}", path.display()))
        };
        let journal: Self = serde_json::from_slice(&bytes).map_err(|e| corrupt(e.to_string()))?;
        // Names come from disk: accept only the single-entry shapes generate() writes.
        let plain = |name: &str, prefix: &str| name.starts_with(prefix) && !name.contains('/');
        if !plain(&journal.staging, STAGING_PREFIX) || !plain(&journal.recovery, RECOVERY_PREFIX) {
            return Err(corrupt("names an entry outside the data directory".into()));
        }
        Ok(Some(journal))
    }

    /// Once the journal is durable, every later start finishes the swap.
    pub(super) fn record(&self, data_dir: &Path) -> Result<(), StorageError> {
        create_dir_restricted(&data_dir.join(&self.recovery))?;
        sync_dir(data_dir)?;
        let json = serde_json::to_vec(self).map_err(|e| StorageError::Corrupt(e.to_string()))?;
        write_secret_file(&data_dir.join(JOURNAL_FILE), &json)
    }

    /// Drops a journal whose swap never started. If the journal cannot be
    /// removed, the staged files stay so the next start installs them.
    pub(super) fn discard(&self, data_dir: &Path) {
        match fs::remove_file(data_dir.join(JOURNAL_FILE)) {
            Err(err) if err.kind() != ErrorKind::NotFound => return,
            _ => {}
        }
        let _ = fs::remove_dir_all(data_dir.join(&self.staging));
        let _ = fs::remove_dir(data_dir.join(&self.recovery));
    }

    /// Renames that finish the swap from the current disk state. A file whose
    /// staged copy remains is not installed yet, so its live version is old.
    pub(super) fn pending_moves(&self, data_dir: &Path) -> Vec<(PathBuf, PathBuf)> {
        let staging = data_dir.join(&self.staging);
        let recovery = data_dir.join(&self.recovery);
        let mut moves = Vec::new();
        for name in BACKUP_FILES {
            let staged = staging.join(name);
            if !staged.exists() {
                continue;
            }
            let retired = if name == DB_FILE {
                &DB_WITH_SIDECARS[..]
            } else {
                std::slice::from_ref(&name)
            };
            for old in retired {
                let live = data_dir.join(old);
                if live.exists() {
                    moves.push((live, recovery.join(old)));
                }
            }
            moves.push((staged, data_dir.join(name)));
        }
        moves
    }

    /// Idempotent, so rerunning after a crash at any point converges.
    pub(super) fn complete(&self, data_dir: &Path) -> Result<(), StorageError> {
        for (from, to) in self.pending_moves(data_dir) {
            fs::rename(from, to)?;
        }
        sync_dir(&data_dir.join(&self.recovery))?;
        sync_dir(data_dir)?;
        fs::remove_file(data_dir.join(JOURNAL_FILE))?;
        sync_dir(data_dir)?;
        let _ = fs::remove_dir_all(data_dir.join(&self.staging));
        Ok(())
    }

    pub(super) fn incomplete(&self, err: StorageError) -> StorageError {
        StorageError::RestoreIncomplete {
            reason: err.to_string(),
            recovery: self.recovery.clone(),
        }
    }
}
