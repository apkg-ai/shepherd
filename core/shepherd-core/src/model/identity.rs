use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::DomainError;
use crate::model::{Actor, ActorKind};

pub const TOKEN_BYTES: usize = 32;
/// Fixed browser-session lifetime; no sliding extension (plan/12).
pub const SESSION_TTL_SECONDS: i64 = 43_200;
pub const IDEMPOTENCY_TTL_DAYS: i64 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCreate {
    pub label: String,
}

/// Deletion-style command acknowledgement ({"ok":true} per plan/07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    pub ok: bool,
}

#[derive(Debug)]
pub struct BrowserSession {
    pub actor: Actor,
    pub csrf_token: SecretString,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug)]
pub struct BrowserSessionGrant {
    pub session_token: SecretString,
    pub session: BrowserSession,
}

/// Agent issuance result: the plaintext token exists only here, once (plan/12).
#[derive(Debug)]
pub struct AgentTokenGrant {
    pub actor: Actor,
    pub token: SecretString,
}

#[derive(Debug)]
pub struct OwnerBootstrap {
    pub actor: Actor,
    pub created: bool,
}

/// Secret carrier: Debug/Display never print the value (plan/12: no secrets in logs).
#[derive(Clone)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

pub fn generate_token() -> SecretString {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("system RNG is available");
    SecretString(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn token_digest(token: &SecretString) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.0.as_bytes()))
}

/// Both sides are SHA-256 digests, so equality leaks nothing invertible; the
/// comparison itself is still constant-time (plan/12).
pub fn digest_matches(computed: &str, stored: &str) -> bool {
    computed.as_bytes().ct_eq(stored.as_bytes()).into()
}

/// Replay AAD component. serde_json's default map is key-ordered, so the body
/// serialization is already canonical.
pub fn canonical_request_hash(method: &str, path: &str, body: &serde_json::Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(method.as_bytes());
    hasher.update(b"\n");
    hasher.update(path.as_bytes());
    hasher.update(b"\n");
    hasher.update(body.to_string().as_bytes());
    URL_SAFE_NO_PAD.encode(hasher.finalize())
}

/// One variant per row of the plan/12 capability matrix, in table order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    ReadProjectResources,
    AdministerProject,
    CreateWorkItems,
    EditDescriptions,
    LowerRequirements,
    ResolveWork,
    AddDependency,
    RemoveDependencyOrUnblock,
    BlockWithReason,
    AuthorDocuments,
    ClaimWork,
    ReviewHumanPolicy,
    ReviewAgentPolicy,
    WithdrawSubmission,
    ManageCredentials,
}

impl Capability {
    pub const ALL: [Capability; 15] = [
        Capability::ReadProjectResources,
        Capability::AdministerProject,
        Capability::CreateWorkItems,
        Capability::EditDescriptions,
        Capability::LowerRequirements,
        Capability::ResolveWork,
        Capability::AddDependency,
        Capability::RemoveDependencyOrUnblock,
        Capability::BlockWithReason,
        Capability::AuthorDocuments,
        Capability::ClaimWork,
        Capability::ReviewHumanPolicy,
        Capability::ReviewAgentPolicy,
        Capability::WithdrawSubmission,
        Capability::ManageCredentials,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Capability::ReadProjectResources => "read-project-resources",
            Capability::AdministerProject => "administer-project",
            Capability::CreateWorkItems => "create-work-items",
            Capability::EditDescriptions => "edit-descriptions",
            Capability::LowerRequirements => "lower-requirements",
            Capability::ResolveWork => "resolve-work",
            Capability::RemoveDependencyOrUnblock => "remove-dependency-or-unblock",
            Capability::AddDependency => "add-dependency",
            Capability::BlockWithReason => "block-with-reason",
            Capability::AuthorDocuments => "author-documents",
            Capability::ClaimWork => "claim-work",
            Capability::ReviewHumanPolicy => "review-human-policy",
            Capability::ReviewAgentPolicy => "review-agent-policy",
            Capability::WithdrawSubmission => "withdraw-submission",
            Capability::ManageCredentials => "manage-credentials",
        }
    }
}

/// The plan/12 matrix, base owner/agent column only. Conditional qualifiers
/// ("idle only", "own claim only", proposal gates) stay at the command sites.
pub fn base_allow(kind: ActorKind, capability: Capability) -> bool {
    let owner = kind == ActorKind::Human;
    match capability {
        Capability::ReadProjectResources => true,
        Capability::AdministerProject => owner,
        Capability::CreateWorkItems => true,
        Capability::EditDescriptions => true,
        Capability::LowerRequirements => owner,
        Capability::ResolveWork => owner,
        Capability::AddDependency => true,
        Capability::RemoveDependencyOrUnblock => owner,
        Capability::BlockWithReason => true,
        Capability::AuthorDocuments => true,
        Capability::ClaimWork => true,
        Capability::ReviewHumanPolicy => owner,
        // Owner may change policy only after withdrawal, never approve directly.
        Capability::ReviewAgentPolicy => !owner,
        Capability::WithdrawSubmission => true,
        Capability::ManageCredentials => owner,
    }
}

pub fn require_capability(actor: &Actor, capability: Capability) -> Result<(), DomainError> {
    if base_allow(actor.kind, capability) {
        Ok(())
    } else {
        Err(DomainError::Forbidden(format!(
            "{} does not hold the {} capability",
            actor.kind.as_str(),
            capability.as_str()
        )))
    }
}

#[cfg(test)]
mod tests;
