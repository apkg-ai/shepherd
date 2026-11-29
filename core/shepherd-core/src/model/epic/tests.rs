use super::*;

#[test]
fn epic_status_round_trips_stored_strings() {
    for status in [
        EpicStatus::Proposed,
        EpicStatus::Open,
        EpicStatus::Active,
        EpicStatus::Done,
        EpicStatus::Cancelled,
    ] {
        assert_eq!(EpicStatus::parse(status.as_str()), Some(status));
    }
    assert_eq!(EpicStatus::parse("blocked"), None);
}

#[test]
fn terminal_statuses_are_done_and_cancelled() {
    assert!(!EpicStatus::Proposed.is_terminal());
    assert!(!EpicStatus::Open.is_terminal());
    assert!(!EpicStatus::Active.is_terminal());
    assert!(EpicStatus::Done.is_terminal());
    assert!(EpicStatus::Cancelled.is_terminal());
}
