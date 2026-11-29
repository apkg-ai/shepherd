use super::*;

#[test]
fn claim_scope_filters_name_each_tables_actor_column() {
    let now = "2026-09-14T00:00:00Z".parse().unwrap();
    let scope = ClaimScope::Actor(ActorId::generate(now));
    assert_eq!(scope.claim_filter(), "actor_id = ?1");
    assert_eq!(scope.submission_filter(), "producer_id = ?1");
    let scope = ClaimScope::Task(TaskId::generate(now));
    assert_eq!(scope.claim_filter(), scope.submission_filter());
}

#[test]
fn revision_checks_follow_the_precondition_contract() {
    assert!(require_revision(Some(1), Revision::INITIAL).is_ok());
    assert!(matches!(
        require_revision(None, Revision::INITIAL),
        Err(DomainError::PreconditionRequired)
    ));
    assert!(matches!(
        require_revision(Some(2), Revision::INITIAL),
        Err(DomainError::RevisionConflict {
            expected: 2,
            actual: 1
        })
    ));
}

#[test]
fn pending_events_sort_by_kind_then_uuid() {
    let now = "2026-09-14T00:00:00Z".parse().unwrap();
    let project = ProjectId::generate(now);
    let first_type = TaskTypeId::generate(now);
    let second_type = TaskTypeId::generate(now);
    let task = TaskId::generate(now);
    let document = DocumentId::generate(now);
    let mut events = [
        PendingEvent::document(document, Revision::INITIAL, task.as_uuid()),
        PendingEvent::submission(Uuid::nil(), 1, task),
        PendingEvent::claim(Uuid::nil(), 1, task),
        PendingEvent::task_type(second_type, Revision::INITIAL),
        PendingEvent::task_type(first_type, Revision::INITIAL),
        PendingEvent::project(project, Revision::INITIAL),
    ];
    events.sort_by_key(|event| (event.kind_rank, event.resource_id));
    assert_eq!(events[0].event_type, "project.changed");
    assert_eq!(events[1].resource_id, first_type.as_uuid());
    assert_eq!(events[2].resource_id, second_type.as_uuid());
    assert_eq!(events[3].event_type, "claim.changed");
    assert_eq!(events[4].event_type, "submission.changed");
    assert_eq!(events[5].event_type, "document.changed");
}

#[test]
fn claim_and_submission_events_reference_the_owning_task() {
    let now = "2026-09-14T00:00:00Z".parse().unwrap();
    let task = TaskId::generate(now);
    let claim = PendingEvent::claim(Uuid::nil(), 7, task);
    assert_eq!(claim.resource_revision, 7);
    assert_eq!(claim.affected_ids, vec![task.as_uuid()]);
    let submission = PendingEvent::submission(Uuid::nil(), 2, task);
    assert_eq!(submission.resource_revision, 2);
    assert_eq!(submission.affected_ids, vec![task.as_uuid()]);
}

#[test]
fn document_events_reference_the_owning_entity() {
    let now = "2026-09-14T00:00:00Z".parse().unwrap();
    let document = DocumentId::generate(now);
    let owner = TaskId::generate(now).as_uuid();
    let event = PendingEvent::document(document, Revision::INITIAL.next().unwrap(), owner);
    assert_eq!(event.event_type, "document.changed");
    assert_eq!(event.resource_id, document.as_uuid());
    assert_eq!(event.resource_revision, 2);
    assert_eq!(event.affected_ids, vec![owner]);
}
