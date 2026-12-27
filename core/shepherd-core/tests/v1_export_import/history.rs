use std::collections::{HashMap, HashSet};

use chrono::TimeDelta;
use shepherd_core::model::{
    ClaimPhase, Clock, DependencyCreate, DocumentKind, DocumentOwner, EventType, ReviewPolicy,
    SessionOutcome, TaskPatch,
};
use uuid::Uuid;

use crate::export::export_all;
use crate::fixtures::*;
use crate::importing::{Body, id_map, imported};

/// Every UUID an event carries.
fn event_uuids(event: &shepherd_core::model::Event) -> Vec<Uuid> {
    let mut ids = vec![
        event.project_id.as_uuid(),
        event.actor_id.as_uuid(),
        event.command_id.as_uuid(),
        event.resource_id,
    ];
    ids.extend(event.affected_ids.iter().copied());
    ids
}

#[tokio::test]
async fn export_and_import_carry_the_event_history() {
    let s = setup().await;
    let project = create_project(&s, "History").await.id;
    let goal = create_goal(&s, project, "G").await;
    let epic = create_epic(&s, project, goal, "E").await;
    let task = create_task_full(
        &s,
        project,
        epic.id,
        "T",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await;
    s.clock.advance(TimeDelta::milliseconds(2));
    let revision = task_revision(&s.store, task.id).await;
    s.store
        .update_task(
            ctx(&s.owner, s.clock.now(), Some(revision)),
            project,
            task.id,
            TaskPatch {
                title: Some("T renamed".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let other = create_task_full(
        &s,
        project,
        epic.id,
        "U",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await;
    // A dependency created and then deleted: its row is gone, its events stay.
    s.clock.advance(TimeDelta::milliseconds(2));
    let dependency = s
        .store
        .create_dependency(
            ctx(&s.owner, s.clock.now(), None),
            project,
            DependencyCreate::Task {
                dependent_id: task.id,
                prerequisite_id: other.id,
            },
        )
        .await
        .unwrap()
        .value;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .delete_dependency(
            ctx(&s.owner, s.clock.now(), Some(dependency.revision.value())),
            project,
            dependency.id,
        )
        .await
        .unwrap();
    // An execute claim released without a session.
    let worker = agent(&s, "worker").await;
    let released = claim(&s, &worker, project, task.id, ClaimPhase::Execute).await;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .release_claim(
            ctx(&worker, s.clock.now(), None),
            project,
            released.claim.id,
            &released.lease_token,
            "release-hash",
        )
        .await
        .unwrap();
    // A claim that reports, leaving a session with its finding revision.
    let finding = create_document(
        &s,
        project,
        DocumentOwner::Task(task.id),
        DocumentKind::Finding,
        "evidence",
    )
    .await;
    let reported = claim(&s, &worker, project, task.id, ClaimPhase::Execute).await;
    report(
        &s,
        &worker,
        project,
        reported.claim.id,
        &reported.lease_token,
        SessionOutcome::Succeeded,
        "done",
        vec![finding.latest_revision_id.as_uuid()],
    )
    .await
    .unwrap();

    let exported = export_all(&s, project).await;
    // The export's events are the source history, oldest first.
    let page = s
        .store
        .list_history(&project, None, &history_params(Some(200), None))
        .await
        .unwrap();
    assert!(page.next_cursor.is_none());
    let mut source_history = page.items;
    source_history.reverse();
    assert_eq!(exported.events, source_history);

    let target = setup().await;
    create_project(&target, "Existing").await;
    let high_water = last_event_id(&target.store).await;
    let copy = imported(&target, &Body::from(&exported)).await;
    let map = id_map(&target, copy).await;

    let page = target
        .store
        .list_history(&copy, None, &history_params(Some(200), None))
        .await
        .unwrap();
    assert!(page.next_cursor.is_none());
    let mut history = page.items;
    history.reverse();
    let (head, tail) = history.split_at(exported.events.len());
    // The imported history keeps each event's shape, in order, then the
    // system.import events follow.
    for (event, source) in head.iter().zip(&exported.events) {
        assert_eq!(event.event_type, source.event_type);
        assert_eq!(event.action, source.action);
        assert_eq!(event.reason, source.reason);
        assert_eq!(event.occurred_at, source.occurred_at);
        assert_eq!(event.resource_revision, source.resource_revision);
    }
    assert!(
        tail.iter().all(|event| event.action == "system.import"),
        "the system.import events follow the history"
    );
    // Fresh ids, above the destination's pre-import high water, ascending.
    assert!(head.iter().all(|event| event.id > high_water));
    assert!(
        head.iter()
            .zip(head.iter().skip(1))
            .all(|(a, b)| a.id < b.id),
        "imported event ids ascend in document order"
    );
    assert!(tail.iter().all(|event| event.id > head.last().unwrap().id));

    // A task.changed event names the task's new id from the response map.
    let new_task = map[&task.id.as_uuid()];
    let mut named_task = 0;
    for (event, source) in head.iter().zip(&exported.events) {
        if source.event_type == EventType::TaskChanged && source.resource_id == task.id.as_uuid() {
            assert_eq!(event.resource_id, new_task);
            named_task += 1;
        }
    }
    assert!(named_task >= 2, "the created and updated task both emit");

    // The reported claim's events agree with the imported session's claim_id.
    let session = &exported.sessions[0];
    let new_claim = map[&session.claim_id];
    let stored_claim: String = sqlx::query_scalar("SELECT claim_id FROM sessions WHERE id = ?1")
        .bind(map[&session.id].to_string())
        .fetch_one(target.store.pool())
        .await
        .unwrap();
    assert_eq!(stored_claim, new_claim.to_string());
    let mut named_claim = 0;
    for (event, source) in head.iter().zip(&exported.events) {
        if source.event_type == EventType::ClaimChanged && source.resource_id == session.claim_id {
            assert_eq!(event.resource_id, new_claim);
            named_claim += 1;
        }
    }
    assert!(named_claim >= 2, "the claim and its report both emit");

    // The released claim and the deleted dependency each share one fresh id.
    for (source_id, kind) in [
        (released.claim.id, EventType::ClaimChanged),
        (dependency.id.as_uuid(), EventType::DependencyChanged),
    ] {
        let news: HashSet<Uuid> = head
            .iter()
            .zip(&exported.events)
            .filter(|(_, source)| source.event_type == kind && source.resource_id == source_id)
            .map(|(event, _)| event.resource_id)
            .collect();
        assert_eq!(
            news.len(),
            1,
            "one new id for every event naming {source_id}"
        );
        assert!(!news.contains(&source_id), "the source id survives nowhere");
    }

    // Events that shared a command id share one new command id.
    let mut commands: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for (event, source) in head.iter().zip(&exported.events) {
        commands
            .entry(source.command_id.as_uuid())
            .or_default()
            .insert(event.command_id.as_uuid());
    }
    for (old, news) in &commands {
        assert_eq!(news.len(), 1, "command {old} maps to one new id");
    }

    // No source UUID survives in any imported event.
    let source_uuids: HashSet<Uuid> = exported.events.iter().flat_map(event_uuids).collect();
    for event in &history {
        for id in event_uuids(event) {
            assert!(!source_uuids.contains(&id), "{id} survived the import");
        }
    }
}

#[tokio::test]
async fn an_actor_named_only_by_events_is_exported() {
    let s = setup().await;
    let project = create_project(&s, "P").await.id;
    let goal = create_goal(&s, project, "G").await;
    let epic = create_epic(&s, project, goal, "E").await;
    let task = create_task_full(
        &s,
        project,
        epic.id,
        "T",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await;
    let worker = agent(&s, "worker").await;
    let grant = claim(&s, &worker, project, task.id, ClaimPhase::Execute).await;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .release_claim(
            ctx(&worker, s.clock.now(), None),
            project,
            grant.claim.id,
            &grant.lease_token,
            "release-hash",
        )
        .await
        .unwrap();

    let exported = export_all(&s, project).await;
    assert!(exported.sessions.is_empty());
    assert!(exported.reviews.is_empty());
    assert!(
        exported.actors.iter().any(|actor| actor.id == worker.id),
        "the events name the worker, so the export carries them"
    );
}
