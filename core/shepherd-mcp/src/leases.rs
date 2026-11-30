use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shepherd_client::Secret;
use uuid::Uuid;

use crate::result::Failure;

/// The leases of claims this process made. Tools name a claim by id; the token itself
/// never reaches the model (plan/12: no tokens in MCP tool arguments).
#[derive(Default)]
pub struct Leases(Mutex<HashMap<Uuid, Held>>);

struct Held {
    project_id: Uuid,
    lease: Secret,
}

impl Leases {
    pub fn hold(&self, project_id: Uuid, claim_id: Uuid, lease: Secret) {
        self.map().insert(claim_id, Held { project_id, lease });
    }

    pub fn lease(&self, project_id: Uuid, claim_id: Uuid) -> Result<Secret, Failure> {
        match self.map().get(&claim_id) {
            Some(held) if held.project_id == project_id => Ok(held.lease.clone()),
            Some(_) => Err(Failure::Refused(format!(
                "claim {claim_id} is not in project {project_id}"
            ))),
            None => Err(Failure::Refused(format!(
                "this server holds no lease for claim {claim_id}; it lapses at its expiry. If you made the claim before this server restarted, repeat shepherd_claim_task with the same idempotency_key and arguments to recover its lease."
            ))),
        }
    }

    pub fn forget(&self, claim_id: Uuid) {
        self.map().remove(&claim_id);
    }

    /// A panic elsewhere never leaves the map half-written, so a poisoned lock is still usable.
    fn map(&self) -> MutexGuard<'_, HashMap<Uuid, Held>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
