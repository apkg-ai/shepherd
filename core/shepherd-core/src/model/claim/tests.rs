use super::*;

#[test]
fn claim_phase_round_trips_stored_strings() {
    for phase in [ClaimPhase::Plan, ClaimPhase::Execute, ClaimPhase::Review] {
        assert_eq!(ClaimPhase::parse(phase.as_str()), Some(phase));
    }
    assert_eq!(ClaimPhase::parse("planning"), None);
}

#[test]
fn claim_status_round_trips_stored_strings() {
    for status in [
        ClaimStatus::Active,
        ClaimStatus::Released,
        ClaimStatus::Expired,
        ClaimStatus::Revoked,
        ClaimStatus::Reported,
    ] {
        assert_eq!(ClaimStatus::parse(status.as_str()), Some(status));
    }
    assert_eq!(ClaimStatus::parse("pending"), None);
}

#[test]
fn validate_ttl_defaults_and_rejects_out_of_range() {
    assert_eq!(validate_ttl(None).unwrap(), 300);
    assert_eq!(validate_ttl(Some(30)).unwrap(), 30);
    assert_eq!(validate_ttl(Some(900)).unwrap(), 900);
    assert!(validate_ttl(Some(29)).is_err());
    assert!(validate_ttl(Some(901)).is_err());
}

#[test]
fn claim_phase_serde_uses_wire_vocabulary() {
    let json = serde_json::to_string(&ClaimPhase::Plan).unwrap();
    assert_eq!(json, r#""plan""#);
    let parsed: ClaimPhase = serde_json::from_str(r#""execute""#).unwrap();
    assert_eq!(parsed, ClaimPhase::Execute);
}

#[test]
fn claim_status_serde_uses_wire_vocabulary() {
    let json = serde_json::to_string(&ClaimStatus::Active).unwrap();
    assert_eq!(json, r#""active""#);
    let parsed: ClaimStatus = serde_json::from_str(r#""revoked""#).unwrap();
    assert_eq!(parsed, ClaimStatus::Revoked);
}

fn sample_claim() -> Claim {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    Claim {
        id: Uuid::nil(),
        task_id: TaskId::from_uuid(Uuid::nil()),
        actor_id: ActorId::from_uuid(Uuid::nil()),
        phase: ClaimPhase::Plan,
        submission_ids: Vec::new(),
        acquired_at: now,
        expires_at: now,
        status: ClaimStatus::Active,
        task_revision: 1,
        plan_revision_ids: Vec::new(),
    }
}

#[test]
fn claim_round_trips_through_json() {
    let claim = sample_claim();
    let json = serde_json::to_string(&claim).unwrap();
    let parsed: Claim = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, claim);
}

#[test]
fn grant_debug_never_shows_the_lease_token() {
    let grant = ClaimGrant {
        claim: sample_claim(),
        lease_token: "lease-sentinel-4f1d".into(),
    };
    let shown = format!("{grant:?} {:?}", Some(&grant));
    assert!(!shown.contains("lease-sentinel-4f1d"), "{shown}");
    assert!(shown.contains("[redacted]"));
}
