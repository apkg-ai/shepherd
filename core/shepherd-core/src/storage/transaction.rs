use std::fs::{self, File, OpenOptions, Permissions};
use std::future::Future;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use sqlx::{Sqlite, Transaction};

use super::{IdempotencyCodec, ReplayKeyProvider, SealedResponse, StorageError, Store};

// Boxed, not AsyncFnOnce: spawned callers trip rustc's AsyncFnOnce "not general enough" limit.
pub type TxFuture<'t, T> = Pin<Box<dyn Future<Output = Result<T, StorageError>> + Send + 't>>;

impl Store {
    // One deferred read transaction = one consistent WAL snapshot (plan/05:
    // context and export read everything from a single snapshot).
    pub(crate) async fn read_transaction(
        &self,
    ) -> Result<Transaction<'static, Sqlite>, StorageError> {
        self.pool().begin().await.map_err(StorageError::from)
    }

    // Write reservation before reads (plan/05): the no-op UPDATE upgrades BEGIN to a write lock.
    pub(crate) async fn begin_command(&self) -> Result<Transaction<'static, Sqlite>, StorageError> {
        let mut tx = self.pool().begin().await?;
        let reserved = sqlx::query("UPDATE command_lock SET value=value WHERE id=1")
            .execute(&mut *tx)
            .await?;
        if reserved.rows_affected() != 1 {
            tx.rollback().await.ok();
            return Err(StorageError::Corrupt(
                "command_lock row missing; write serialization unavailable".into(),
            ));
        }
        Ok(tx)
    }

    // Test-support only (plan step-000 review R-01): production callers must
    // go through domain_transaction so live_actor, capability and audit
    // checks cannot be bypassed.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn command_transaction<T, F>(&self, command: F) -> Result<T, StorageError>
    where
        F: for<'t> FnOnce(&'t mut Transaction<'static, Sqlite>) -> TxFuture<'t, T>,
    {
        let mut tx = self.begin_command().await?;
        match command(&mut tx).await {
            Ok(value) => {
                tx.commit().await?;
                Ok(value)
            }
            Err(err) => {
                tx.rollback().await.ok();
                Err(err)
            }
        }
    }
}

/// Production replay codec (plan/12): AES-256-GCM, random 96-bit nonce,
/// caller-supplied authenticated associated data.
pub struct AesGcmCodec {
    // Key schedule derived once; the provider is only needed at construction.
    cipher: Aes256Gcm,
}

impl AesGcmCodec {
    pub fn new(provider: Arc<dyn ReplayKeyProvider>) -> Self {
        Self {
            cipher: Aes256Gcm::new(&(*provider.key()).into()),
        }
    }
}

impl IdempotencyCodec for AesGcmCodec {
    fn seal_bytes(&self, aad: &[u8], plaintext: &[u8]) -> Result<SealedResponse, StorageError> {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).expect("system RNG is available");
        let ciphertext = self
            .cipher
            .encrypt(
                &nonce.into(),
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| StorageError::Codec("seal failed".into()))?;
        Ok(SealedResponse {
            ciphertext,
            nonce: nonce.to_vec(),
        })
    }

    fn open_bytes(&self, aad: &[u8], sealed: &SealedResponse) -> Result<Vec<u8>, StorageError> {
        let nonce: [u8; 12] = sealed
            .nonce
            .as_slice()
            .try_into()
            .map_err(|_| StorageError::Codec("nonce must be 12 bytes".into()))?;
        self.cipher
            .decrypt(
                &nonce.into(),
                Payload {
                    msg: &sealed.ciphertext,
                    aad,
                },
            )
            .map_err(|_| StorageError::Codec("authentication failed".into()))
    }
}

/// Stands in for a missing replay key in diagnostic-only mode: nothing can be
/// sealed, and no stored seal opens.
pub struct UnavailableCodec;

impl IdempotencyCodec for UnavailableCodec {
    fn seal_bytes(&self, _aad: &[u8], _plaintext: &[u8]) -> Result<SealedResponse, StorageError> {
        Err(StorageError::Codec("the replay key is missing".into()))
    }

    fn open_bytes(&self, _aad: &[u8], _sealed: &SealedResponse) -> Result<Vec<u8>, StorageError> {
        Err(StorageError::Codec("the replay key is missing".into()))
    }
}

/// Loads `<data-dir>/replay-key`. Missing key on an existing install is the
/// caller's diagnostic-only signal; never regenerate one here (plan/12).
pub struct FileReplayKeyProvider {
    key: [u8; 32],
}

impl FileReplayKeyProvider {
    pub fn load(path: &Path) -> Result<Self, StorageError> {
        verify_secret_file_mode(path)?;
        let bytes = fs::read(path)?;
        let key: [u8; 32] = bytes.try_into().map_err(|_| {
            StorageError::CredentialFile(format!(
                "replay key at {} must be exactly 32 bytes; restore it from a \
                 backup (or delete the whole data directory to start fresh)",
                path.display()
            ))
        })?;
        Ok(Self { key })
    }

    /// Fresh installs only: the caller must have proven the database is absent.
    pub fn provision(path: &Path) -> Result<Self, StorageError> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("system RNG is available");
        write_secret_file(path, &key)?;
        Ok(Self { key })
    }
}

impl ReplayKeyProvider for FileReplayKeyProvider {
    fn key(&self) -> &[u8; 32] {
        &self.key
    }
}

/// Writes 0600 under a 0700 parent, replacing any previous contents (plan/12).
pub fn write_secret_file(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let parent = path.parent().ok_or_else(|| {
        StorageError::CredentialFile(format!("{} has no parent directory", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    fs::set_permissions(parent, Permissions::from_mode(0o700))?;
    let name = path.file_name().ok_or_else(|| {
        StorageError::CredentialFile(format!("{} has no file name", path.display()))
    })?;
    // Unique unpredictable staging name created with O_CREAT|O_EXCL: a
    // pre-existing symlink there cannot be followed, and rename() replaces
    // the target itself, never what a symlink at the target points to.
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).expect("system RNG is available");
    let staging = parent.join(format!(
        ".{}.tmp-{}",
        name.to_string_lossy(),
        u64::from_be_bytes(nonce)
    ));
    let staged = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staging)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&staging, path)?;
        // The staging file is durable; make the renamed directory entry durable
        // too, so a power loss cannot lose the secret the DB now references.
        fs::File::open(parent)?.sync_all()
    })();
    if staged.is_err() {
        let _ = fs::remove_file(&staging);
    }
    Ok(staged?)
}

/// Backup-restore parity with plan/13: reject secrets readable by group/others.
pub fn verify_secret_file_mode(path: &Path) -> Result<(), StorageError> {
    let mode = fs::metadata(path)?.permissions().mode();
    if mode & 0o077 != 0 {
        return Err(StorageError::CredentialFile(format!(
            "{} is readable by group or others (mode {:o}); expected 0600",
            path.display(),
            mode & 0o777
        )));
    }
    Ok(())
}

/// Advisory cross-process lock on `<data-dir>/daemon.lock`; held until drop
/// (plan/05: reject second daemon ownership).
pub struct DaemonLock {
    _file: File,
}

impl DaemonLock {
    pub fn acquire(path: &Path) -> Result<Self, StorageError> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.try_lock().map_err(|err| match err {
            fs::TryLockError::WouldBlock => StorageError::DaemonLocked {
                path: path.to_path_buf(),
            },
            fs::TryLockError::Error(err) => StorageError::Io(err),
        })?;
        Ok(Self { _file: file })
    }
}

#[cfg(test)]
mod tests;
