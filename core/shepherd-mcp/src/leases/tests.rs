use shepherd_client::Secret;
use uuid::Uuid;

use super::Leases;
use crate::result::Failure;

fn refusal(failure: Failure) -> String {
    match failure {
        Failure::Refused(detail) => detail,
        Failure::Client(err) => panic!("expected a local refusal, got {err}"),
    }
}

#[test]
fn a_held_lease_is_found_by_claim_in_its_project_only() {
    let leases = Leases::default();
    let (project, other, claim) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    leases.hold(project, claim, Secret::new("lease".into()));
    assert_eq!(leases.lease(project, claim).unwrap().expose(), "lease");
    let detail = refusal(leases.lease(other, claim).err().unwrap());
    assert!(detail.contains("is not in project"), "{detail}");
}

#[test]
fn a_forgotten_or_unknown_claim_points_at_recovery() {
    let leases = Leases::default();
    let (project, claim) = (Uuid::from_u128(1), Uuid::from_u128(3));
    leases.hold(project, claim, Secret::new("lease".into()));
    leases.forget(claim);
    let detail = refusal(leases.lease(project, claim).err().unwrap());
    assert!(detail.contains("holds no lease"), "{detail}");
    assert!(detail.contains("same idempotency_key"), "{detail}");
    assert!(!detail.contains("lease\""), "{detail}");
}

#[test]
fn a_later_grant_for_the_same_claim_replaces_the_lease() {
    let leases = Leases::default();
    let (project, claim) = (Uuid::from_u128(1), Uuid::from_u128(3));
    leases.hold(project, claim, Secret::new("first".into()));
    leases.hold(project, claim, Secret::new("second".into()));
    assert_eq!(leases.lease(project, claim).unwrap().expose(), "second");
}
