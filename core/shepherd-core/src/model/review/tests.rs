use super::*;

#[test]
fn submission_kind_round_trips_stored_strings() {
    for kind in [SubmissionKind::Plan, SubmissionKind::Work] {
        assert_eq!(SubmissionKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(SubmissionKind::parse("review"), None);
}

#[test]
fn submission_status_round_trips_stored_strings() {
    for status in [
        SubmissionStatus::Pending,
        SubmissionStatus::Accepted,
        SubmissionStatus::Rejected,
        SubmissionStatus::Withdrawn,
    ] {
        assert_eq!(SubmissionStatus::parse(status.as_str()), Some(status));
    }
    assert_eq!(SubmissionStatus::parse("active"), None);
}

#[test]
fn review_decision_round_trips_stored_strings() {
    for decision in [ReviewDecision::Approve, ReviewDecision::Reject] {
        assert_eq!(ReviewDecision::parse(decision.as_str()), Some(decision));
    }
    assert_eq!(ReviewDecision::parse("withdraw"), None);
}

#[test]
fn review_decision_serde_uses_wire_vocabulary() {
    let json = serde_json::to_string(&ReviewDecision::Approve).unwrap();
    assert_eq!(json, r#""approve""#);
    let parsed: ReviewDecision = serde_json::from_str(r#""reject""#).unwrap();
    assert_eq!(parsed, ReviewDecision::Reject);
}

#[test]
fn submission_round_trips_through_json() {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    let submission = Submission {
        id: Uuid::nil(),
        revision: Revision::INITIAL,
        created_at: now,
        updated_at: now,
        task_id: TaskId::from_uuid(Uuid::nil()),
        kind: SubmissionKind::Plan,
        producer_id: ActorId::from_uuid(Uuid::nil()),
        document_revision_ids: vec![Uuid::nil()],
        session_id: Uuid::nil(),
        policy: ReviewPolicy::Human,
        status: SubmissionStatus::Pending,
        created_context_revision: 1,
    };
    let json = serde_json::to_string(&submission).unwrap();
    let parsed: Submission = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, submission);
}

#[test]
fn review_round_trips_through_json() {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    let review = Review {
        id: Uuid::nil(),
        submission_id: Uuid::nil(),
        actor_id: ActorId::from_uuid(Uuid::nil()),
        decision: ReviewDecision::Reject,
        reason: "missing output".into(),
        created_at: now,
    };
    let json = serde_json::to_string(&review).unwrap();
    let parsed: Review = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, review);
}
