use super::*;

fn ts(value: &str) -> DateTime<Utc> {
    value.parse().unwrap()
}

#[test]
fn generated_ids_are_uuid_v7_ordered_by_time() {
    let earlier = ActorId::generate(ts("2026-09-14T00:00:00Z"));
    let later = ActorId::generate(ts("2026-09-15T00:00:00Z"));
    assert_eq!(earlier.as_uuid().get_version_num(), 7);
    assert!(earlier < later);
}

#[test]
fn typed_ids_round_trip_through_text() {
    let id = CommandId::generate(ts("2026-09-14T00:00:00Z"));
    let parsed: CommandId = id.to_string().parse().unwrap();
    assert_eq!(parsed, id);
    assert!("not-a-uuid".parse::<CommandId>().is_err());
}

#[test]
fn pre_epoch_timestamps_do_not_panic() {
    let id = ActorId::generate(ts("1969-01-01T00:00:00Z"));
    assert_eq!(id.as_uuid().get_version_num(), 7);
}

#[test]
fn same_millisecond_ids_are_monotonic() {
    let now = ts("2026-09-14T00:00:00Z");
    let first = ActorId::generate(now);
    let second = ActorId::generate(now);
    let third = ActorId::generate(now);
    assert!(first < second);
    assert!(second < third);
}

#[test]
fn revision_starts_at_one_and_increments() {
    assert_eq!(Revision::INITIAL.value(), 1);
    assert_eq!(Revision::INITIAL.next().unwrap().value(), 2);
    assert_eq!(
        Revision::from_stored("r", 3).unwrap(),
        Revision::INITIAL.next().unwrap().next().unwrap()
    );
    for bad in [0, -1] {
        assert!(matches!(
            Revision::from_stored("r", bad),
            Err(DomainError::Storage(StorageError::Corrupt(_)))
        ));
    }
}

#[test]
fn revisions_stop_at_the_contract_maximum() {
    let max = Revision::from_stored("r", i32::MAX.into()).unwrap();
    assert_eq!(max, Revision::MAX);
    assert!(matches!(max.next(), Err(DomainError::InvalidState(_))));
    assert!(matches!(
        Revision::from_stored("r", i64::from(i32::MAX) + 1),
        Err(DomainError::InvalidState(_))
    ));
}

#[test]
fn dependency_level_round_trips_stored_strings() {
    for level in [DependencyLevel::Epic, DependencyLevel::Task] {
        assert_eq!(DependencyLevel::parse(level.as_str()), Some(level));
    }
    assert_eq!(DependencyLevel::parse("goal"), None);
}

#[test]
fn dependency_create_reports_its_level() {
    let now = ts("2026-09-14T00:00:00Z");
    let epic_link = DependencyCreate::Epic {
        dependent_id: EpicId::generate(now),
        prerequisite_id: EpicId::generate(now),
    };
    assert_eq!(epic_link.level(), DependencyLevel::Epic);
    let task_link = DependencyCreate::Task {
        dependent_id: TaskId::generate(now),
        prerequisite_id: TaskId::generate(now),
    };
    assert_eq!(task_link.level(), DependencyLevel::Task);
}

#[test]
fn entity_status_converts_from_both_levels() {
    assert_eq!(
        EntityStatus::from(EpicStatus::Proposed).as_str(),
        "proposed"
    );
    assert_eq!(EntityStatus::from(EpicStatus::Open).as_str(), "open");
    assert_eq!(EntityStatus::from(EpicStatus::Active).as_str(), "active");
    assert_eq!(EntityStatus::from(EpicStatus::Done).as_str(), "done");
    assert_eq!(
        EntityStatus::from(EpicStatus::Cancelled).as_str(),
        "cancelled"
    );
    assert_eq!(
        EntityStatus::from(TaskStatus::Proposed).as_str(),
        "proposed"
    );
    assert_eq!(EntityStatus::from(TaskStatus::Open).as_str(), "open");
    assert_eq!(EntityStatus::from(TaskStatus::Active).as_str(), "active");
    assert_eq!(EntityStatus::from(TaskStatus::Done).as_str(), "done");
    assert_eq!(
        EntityStatus::from(TaskStatus::Cancelled).as_str(),
        "cancelled"
    );
}

#[test]
fn actor_kind_round_trips_stored_strings() {
    for kind in [ActorKind::Human, ActorKind::Agent] {
        assert_eq!(ActorKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(ActorKind::parse("owner"), None);
}

#[test]
fn system_clock_truncates_to_milliseconds() {
    let now = SystemClock.now();
    assert_eq!(now.timestamp_subsec_nanos() % 1_000_000, 0);
}

#[test]
fn test_clock_is_controllable() {
    let clock = TestClock::new(ts("2026-09-14T00:00:00Z"));
    assert_eq!(clock.now(), ts("2026-09-14T00:00:00Z"));
    clock.advance(chrono::TimeDelta::seconds(90));
    assert_eq!(clock.now(), ts("2026-09-14T00:01:30Z"));
    clock.set(ts("2026-09-14T12:00:00.5Z"));
    assert_eq!(clock.now(), ts("2026-09-14T12:00:00.500Z"));
}

#[test]
fn test_clock_advance_keeps_millisecond_precision() {
    let clock = TestClock::new(ts("2026-09-14T00:00:00Z"));
    clock.advance(chrono::TimeDelta::microseconds(1500));
    assert_eq!(clock.now(), ts("2026-09-14T00:00:00.001Z"));
    assert_eq!(clock.now().timestamp_subsec_nanos() % 1_000_000, 0);
}
