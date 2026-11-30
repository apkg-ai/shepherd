use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, Serializer};

use crate::generated::types::{Actor, Claim, ContextBundle};
use crate::transport::Secret;

// The generator derives Debug on every field, so the wire types that carry a
// credential are written here with redacting Secret fields instead.

#[derive(Debug, Clone, Deserialize)]
pub struct ClaimGrant {
    pub claim: Claim,
    pub context: ContextBundle,
    pub lease_token: Secret,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentToken {
    pub actor: Actor,
    pub token: Secret,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrowserSession {
    pub actor: Actor,
    pub csrf_token: Secret,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionLogin {
    #[serde(serialize_with = "expose")]
    pub owner_token: Secret,
}

fn expose<S: Serializer>(secret: &Secret, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(secret.expose())
}
