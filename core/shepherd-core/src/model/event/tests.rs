use super::*;

fn sample() -> Event {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    Event {
        id: 42,
        project_id: ProjectId::from_uuid(Uuid::nil()),
        actor_id: ActorId::from_uuid(Uuid::nil()),
        command_id: CommandId::from_uuid(Uuid::nil()),
        event_type: EventType::TaskChanged,
        resource_id: Uuid::nil(),
        resource_revision: 3,
        occurred_at: now,
        affected_ids: vec![Uuid::nil()],
        action: "updateTask".into(),
        reason: "".into(),
    }
}

#[test]
fn event_round_trips_through_json() {
    let event = sample();
    let json = serde_json::to_string(&event).unwrap();
    let parsed: Event = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, event);
}

#[test]
fn event_id_serializes_as_decimal_string_and_type_as_wire_key() {
    let value = serde_json::to_value(sample()).unwrap();
    assert_eq!(value["id"], serde_json::json!("42"));
    assert_eq!(value["type"], serde_json::json!("task.changed"));
}

#[test]
fn event_id_rejects_non_positive_and_padded_strings() {
    for bad in ["0", "-1", "01", "+2", "abc", ""] {
        let json = serde_json::to_string(&sample())
            .unwrap()
            .replace("\"42\"", &format!("\"{bad}\""));
        assert!(serde_json::from_str::<Event>(&json).is_err(), "{bad}");
    }
}

#[test]
fn event_type_round_trips_stored_strings() {
    for name in [
        "project.changed",
        "goal.changed",
        "epic.changed",
        "task.changed",
        "dependency.changed",
        "claim.changed",
        "session.recorded",
        "document.changed",
        "submission.changed",
        "review.recorded",
        "task_type.changed",
    ] {
        let parsed = EventType::parse(name).unwrap();
        assert_eq!(parsed.as_str(), name);
    }
    assert_eq!(EventType::parse("claim.created"), None);
}
