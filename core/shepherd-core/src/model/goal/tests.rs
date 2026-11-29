use super::*;

#[test]
fn empty_goal_is_not_completed() {
    assert!(!goal_completed(&Counts::ZERO));
}

#[test]
fn goal_completes_only_when_every_epic_is_done() {
    let all_done = Counts {
        total: 3,
        done: 3,
        cancelled: 0,
        waived: 0,
    };
    assert!(goal_completed(&all_done));

    let one_cancelled = Counts {
        total: 3,
        done: 2,
        cancelled: 1,
        waived: 0,
    };
    assert!(!goal_completed(&one_cancelled));
}
