use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;
use shepherd_client::types::ClaimGrant;
use shepherd_client::{ByteStream, Error, Secret, read_private_file};
use uuid::Uuid;

use crate::exit::Failure;

/// A new 0600 file reserved before the request, so an existing path fails first; removed unless filled.
pub struct Reserved {
    path: PathBuf,
    file: Option<File>,
}

impl Reserved {
    pub fn create(path: &Path) -> Result<Self, Failure> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|err| Failure::Usage(format!("{}: {err}", path.display())))?;
        Ok(Self {
            path: path.to_path_buf(),
            file: Some(file),
        })
    }

    /// Runs after the request, so the error says what became of the file for the caller's report.
    pub fn fill(mut self, bytes: &[u8]) -> Result<(), String> {
        self.write(bytes)?;
        self.keep()
    }

    /// Writes the body as it arrives; one that breaks off or cannot be written removes the file.
    pub async fn stream_into(mut self, body: &mut ByteStream) -> Result<PathBuf, Interrupted> {
        while let Some(chunk) = body.next_chunk().await.map_err(Interrupted::Source)? {
            self.write(&chunk).map_err(Interrupted::Sink)?;
        }
        self.keep().map_err(Interrupted::Sink)?;
        Ok(self.path.clone())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let file = self.file.as_mut().expect("a reservation is filled once");
        file.write_all(bytes)
            .map_err(|err| format!("{}: {err}; the file was removed", self.path.display()))
    }

    /// A complete file is kept even when its sync fails: it may hold the only copy of a secret.
    fn keep(&mut self) -> Result<(), String> {
        let file = self.file.take().expect("a reservation is filled once");
        file.sync_all().map_err(|err| {
            format!(
                "{}: not synced to disk: {err}; the complete file was kept",
                self.path.display()
            )
        })
    }

    /// One secret on one line: the token-file format `--token-file` reads.
    pub fn fill_secret(self, secret: &Secret) -> Result<(), String> {
        self.fill(format!("{}\n", secret.expose()).as_bytes())
    }
}

/// Why a streamed body did not reach its destination.
pub enum Interrupted {
    /// The body broke off in transit.
    Source(Error),
    /// It could not be written here.
    Sink(String),
}

impl Drop for Reserved {
    fn drop(&mut self) {
        if self.file.take().is_some() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// What claimant commands need from a lease record: the claim's path ids and X-Lease-Token.
#[derive(Deserialize)]
pub struct Lease {
    pub project_id: Uuid,
    pub claim_id: Uuid,
    pub lease_token: Secret,
}

/// The grant carries no project id, so the record adds the one the claim was made in.
pub fn lease_record(project_id: Uuid, grant: &ClaimGrant) -> Vec<u8> {
    let record = json!({
        "project_id": project_id,
        "task_id": grant.claim.task_id,
        "claim_id": grant.claim.id,
        "phase": grant.claim.phase,
        "lease_token": grant.lease_token.expose(),
    });
    let mut bytes = serde_json::to_vec_pretty(&record).expect("lease records serialize");
    bytes.push(b'\n');
    bytes
}

pub fn read_lease(path: &Path) -> Result<Lease, Failure> {
    let raw = read_private_file(path, "lease file")?;
    serde_json::from_str(&raw)
        .map_err(|err| Failure::Usage(format!("lease file {}: {err}", path.display())))
}

#[cfg(test)]
mod tests;
