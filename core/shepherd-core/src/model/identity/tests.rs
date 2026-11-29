use chrono::{DateTime, Utc};

use super::*;
use crate::model::ActorId;

fn actor(kind: ActorKind) -> Actor {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    Actor {
        id: ActorId::generate(now),
        kind,
        label: "someone".to_string(),
        revoked: false,
        created_at: now,
    }
}

#[test]
fn secret_string_redacts_debug_and_display() {
    let secret = SecretString::new("owner-token-value".to_string());
    assert_eq!(format!("{secret:?}"), "[redacted]");
    assert_eq!(format!("{secret}"), "[redacted]");
    assert_eq!(secret.expose(), "owner-token-value");
}

#[test]
fn generated_tokens_are_32_random_bytes_base64url() {
    let first = generate_token();
    let second = generate_token();
    assert_ne!(first.expose(), second.expose());
    let decoded = URL_SAFE_NO_PAD.decode(first.expose()).unwrap();
    assert_eq!(decoded.len(), TOKEN_BYTES);
}

#[test]
fn token_digest_is_deterministic_sha256() {
    let token = SecretString::new("fixed".to_string());
    let digest = token_digest(&token);
    assert_eq!(digest, token_digest(&token));
    assert_ne!(digest, token_digest(&SecretString::new("other".into())));
    assert_eq!(URL_SAFE_NO_PAD.decode(&digest).unwrap().len(), 32);
    assert!(digest_matches(&digest, &token_digest(&token)));
    assert!(!digest_matches(&digest, "different"));
}

#[test]
fn canonical_request_hash_ignores_json_key_order() {
    let a: serde_json::Value = serde_json::from_str(r#"{"b":1,"a":{"y":2,"x":3}}"#).unwrap();
    let b: serde_json::Value = serde_json::from_str(r#"{"a":{"x":3,"y":2},"b":1}"#).unwrap();
    assert_eq!(
        canonical_request_hash("POST", "/api/v1/agents", &a),
        canonical_request_hash("POST", "/api/v1/agents", &b)
    );
    assert_ne!(
        canonical_request_hash("POST", "/api/v1/agents", &a),
        canonical_request_hash("POST", "/api/v1/agents/other", &a)
    );
    assert_ne!(
        canonical_request_hash("POST", "/api/v1/agents", &a),
        canonical_request_hash("DELETE", "/api/v1/agents", &a)
    );
}

// One assertion per plan/12 table row: (owner column, agent column).
#[test]
fn capability_matrix_matches_plan12_table() {
    let expected = [
        (Capability::ReadProjectResources, true, true),
        (Capability::AdministerProject, true, false),
        (Capability::CreateWorkItems, true, true),
        (Capability::EditDescriptions, true, true),
        (Capability::LowerRequirements, true, false),
        (Capability::ResolveWork, true, false),
        (Capability::AddDependency, true, true),
        (Capability::RemoveDependencyOrUnblock, true, false),
        (Capability::BlockWithReason, true, true),
        (Capability::AuthorDocuments, true, true),
        (Capability::ClaimWork, true, true),
        (Capability::ReviewHumanPolicy, true, false),
        (Capability::ReviewAgentPolicy, false, true),
        (Capability::WithdrawSubmission, true, true),
        (Capability::ManageCredentials, true, false),
    ];
    assert_eq!(expected.len(), Capability::ALL.len());
    for (capability, owner, agent) in expected {
        assert_eq!(
            base_allow(ActorKind::Human, capability),
            owner,
            "owner column for {}",
            capability.as_str()
        );
        assert_eq!(
            base_allow(ActorKind::Agent, capability),
            agent,
            "agent column for {}",
            capability.as_str()
        );
    }
}

#[test]
fn agent_is_denied_human_review_capability() {
    let err =
        require_capability(&actor(ActorKind::Agent), Capability::ReviewHumanPolicy).unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));
    assert_eq!(err.code(), "forbidden");
}

#[test]
fn agents_cannot_manage_credentials_and_owners_cannot_agent_review() {
    assert!(matches!(
        require_capability(&actor(ActorKind::Agent), Capability::ManageCredentials),
        Err(DomainError::Forbidden(_))
    ));
    assert!(matches!(
        require_capability(&actor(ActorKind::Human), Capability::ReviewAgentPolicy),
        Err(DomainError::Forbidden(_))
    ));
    assert!(require_capability(&actor(ActorKind::Human), Capability::ManageCredentials).is_ok());
    assert!(require_capability(&actor(ActorKind::Agent), Capability::ClaimWork).is_ok());
}

#[test]
fn capability_names_are_distinct() {
    let mut names: Vec<&str> = Capability::ALL.iter().map(|c| c.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), Capability::ALL.len());
}
