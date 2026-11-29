use super::*;

#[test]
fn task_status_round_trips_stored_strings() {
    for status in [
        TaskStatus::Proposed,
        TaskStatus::Open,
        TaskStatus::Active,
        TaskStatus::Done,
        TaskStatus::Cancelled,
    ] {
        assert_eq!(TaskStatus::parse(status.as_str()), Some(status));
    }
    assert_eq!(TaskStatus::parse("blocked"), None);
}

#[test]
fn terminal_statuses_are_done_and_cancelled() {
    assert!(!TaskStatus::Proposed.is_terminal());
    assert!(!TaskStatus::Open.is_terminal());
    assert!(!TaskStatus::Active.is_terminal());
    assert!(TaskStatus::Done.is_terminal());
    assert!(TaskStatus::Cancelled.is_terminal());
}

#[test]
fn task_phase_round_trips_stored_strings() {
    for phase in [
        TaskPhase::Planning,
        TaskPhase::PlanReview,
        TaskPhase::Execution,
        TaskPhase::WorkReview,
        TaskPhase::Complete,
    ] {
        assert_eq!(TaskPhase::parse(phase.as_str()), Some(phase));
    }
    assert_eq!(TaskPhase::parse("idle"), None);
}

#[test]
fn task_patch_emptiness() {
    assert!(TaskPatch::default().is_empty());

    let title_only = TaskPatch {
        title: Some("New".into()),
        ..Default::default()
    };
    assert!(!title_only.is_empty());

    let desc_change = TaskPatch {
        description: Some("Changed".into()),
        ..Default::default()
    };
    assert!(!desc_change.is_empty());

    let policy_change = TaskPatch {
        plan_review: Some(ReviewPolicy::Agent),
        ..Default::default()
    };
    assert!(!policy_change.is_empty());
}
