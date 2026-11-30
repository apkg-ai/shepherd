use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shepherd_client::Secret;
use uuid::Uuid;

use crate::result::Failure;

/// The leases of claims this process made. Tools name a claim by id; the token itself
/// never reaches the model (plan/12: no tokens in MCP tool arguments). A lease outlives its
/// claim, so a same-key retry of release or report still reaches the daemon's stored result.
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
                "this server holds no lease for claim {claim_id}. If you made the claim before this server restarted and it has not expired, repeat shepherd_claim_task with the same idempotency_key and arguments to recover its lease; once it has expired, claim the task again with a new idempotency_key."
            ))),
        }
    }

    /// A panic elsewhere never leaves the map half-written, so a poisoned lock is still usable.
    fn map(&self) -> MutexGuard<'_, HashMap<Uuid, Held>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
