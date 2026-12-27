use std::collections::HashSet;

use shepherd_core::commands::Replay;
use shepherd_core::error::DomainError;
use shepherd_core::model::{
    Actor, ActorId, ClaimInput, ClaimPhase, Clock, TaskId, TaskPhase, TaskStatus,
};
use shepherd_core::portability::IMPORT_REASON;
use shepherd_core::queries::TaskView;
use uuid::Uuid;

use crate::export::{Exported, export_all};
use crate::fixtures::*;
use crate::importing::*;
use crate::rich::{Rich, rich_project};

async fn rich_export() -> (Setup, Rich, Exported) {
    let s = setup().await;
    let rich = rich_project(&s).await;
    let exported = export_all(&s, rich.project).await;
    (s, rich, exported)
}

fn old_ids(exported: &Exported) -> HashSet<Uuid> {
    let mut ids = HashSet::from([exported.project.as_ref().unwrap().id.as_uuid()]);
    ids.extend(exported.goals.iter().map(|goal| goal.id.as_uuid()));
    ids.extend(exported.epics.iter().map(|view| view.epic.id.as_uuid()));
    ids.extend(exported.tasks.iter().map(|view| view.task.id.as_uuid()));
    ids.extend(exported.task_types.iter().map(|kind| kind.id.as_uuid()));
    ids.extend(exported.dependencies.iter().map(|dep| dep.id.as_uuid()));
    ids.extend(exported.documents.iter().map(|doc| doc.id.as_uuid()));
    ids.extend(exported.revisions.iter().map(|rev| rev.id.as_uuid()));
    ids.extend(
        exported
            .sessions
            .iter()
            .flat_map(|session| [session.id, session.claim_id]),
    );
    ids.extend(exported.submissions.iter().map(|submission| submission.id));
    ids.extend(exported.reviews.iter().map(|review| review.id));
    ids.extend(exported.actors.iter().map(|actor| actor.id.as_uuid()));
    for event in &exported.events {
        ids.insert(event.project_id.as_uuid());
        ids.insert(event.actor_id.as_uuid());
        ids.insert(event.command_id.as_uuid());
        ids.insert(event.resource_id);
        ids.extend(event.affected_ids.iter().copied());
    }
    ids
}

fn view(exported: &Exported, id: TaskId) -> &TaskView {
    exported
        .tasks
        .iter()
        .find(|view| view.task.id == id)
        .expect("task exported")
}

fn reason_codes(view: &TaskView) -> Vec<&str> {
    view.eligibility
        .reasons
        .iter()
        .map(|reason| reason.code.as_str())
        .collect()
}

#[tokio::test]
async fn import_remaps_every_uuid_and_returns_the_complete_map() {
    let (_source, _rich, exported) = rich_export().await;
    let target = setup().await;
    let project = imported(&target, &Body::from(&exported)).await;
    let map = id_map(&target, project).await;

    let old = old_ids(&exported);
    assert_eq!(map.keys().copied().collect::<HashSet<_>>(), old);
    assert_eq!(
        map[&exported.project.as_ref().unwrap().id.as_uuid()],
        project.as_uuid()
    );
    let fresh: HashSet<_> = map.values().collect();
    assert_eq!(fresh.len(), map.len(), "every old id gets its own new id");

    let dump = dump(&target.store).await;
    for id in &old {
        assert!(!dump.contains(&id.to_string()), "{id} survived the import");
    }
    for id in map.values() {
        assert!(dump.contains(&id.to_string()), "{id} is stored");
    }
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM claims")
        .fetch_one(target.store.pool())
        .await
        .unwrap();
    assert_eq!(claims, 0, "historical claim ids map without claim rows");
    assert!(staging_is_empty(&target.store));
}

#[tokio::test]
async fn import_withdraws_pending_and_returns_review_phases() {
    let (_source, rich, exported) = rich_export().await;
    let target = setup().await;
    let project = imported(&target, &Body::from(&exported)).await;
    let map = id_map(&target, project).await;
    let task = |id: TaskId| TaskId::from_uuid(map[&id.as_uuid()]);

    for (old, phase) in [
        (rich.pending_task, TaskPhase::Execution),
        (rich.plan_review_task, TaskPhase::Planning),
    ] {
        let source = &view(&exported, old).task;
        let imported = target.store.get_task(&project, &task(old)).await.unwrap();
        assert_eq!(imported.phase, phase);
        assert_eq!(imported.status, source.status);
        assert_eq!(imported.revision.value(), source.revision.value() + 1);
    }
    let withdrawn: Vec<(String, String)> =
        sqlx::query_as("SELECT status, withdraw_reason FROM submissions WHERE task_id IN (?1, ?2)")
            .bind(task(rich.pending_task).to_string())
            .bind(task(rich.plan_review_task).to_string())
            .fetch_all(target.store.pool())
            .await
            .unwrap();
    assert_eq!(
        withdrawn,
        vec![("withdrawn".to_string(), IMPORT_REASON.to_string()); 2]
    );
    let pending: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM submissions WHERE status = 'pending'")
            .fetch_one(target.store.pool())
            .await
            .unwrap();
    assert_eq!(pending, 0);
}

#[tokio::test]
async fn import_keeps_terminal_and_active_work_unclaimed_and_recomputes_views() {
    let (_source, rich, exported) = rich_export().await;
    let target = setup().await;
    let project = imported(&target, &Body::from(&exported)).await;
    let map = id_map(&target, project).await;
    let again = export_all(&target, project).await;
    let task = |id: TaskId| view(&again, TaskId::from_uuid(map[&id.as_uuid()]));

    assert_eq!(task(rich.done_task).task.status, TaskStatus::Done);
    let cancelled = &task(rich.cancelled_task).task;
    assert_eq!(cancelled.status, TaskStatus::Cancelled);
    assert_eq!(
        cancelled.cancellation.as_ref().unwrap().reason,
        "out of scope"
    );
    let source_active = view(&exported, rich.active_task);
    let active = task(rich.active_task);
    assert_eq!(active.task.status, source_active.task.status);
    assert_eq!(active.task.phase, source_active.task.phase);
    assert!(reason_codes(source_active).contains(&"claimed"));
    assert!(
        !reason_codes(active).contains(&"claimed"),
        "eligibility is recomputed without the source claim"
    );

    for source in &exported.epics {
        let imported = again
            .epics
            .iter()
            .find(|view| view.epic.id.as_uuid() == map[&source.epic.id.as_uuid()])
            .unwrap();
        assert_eq!(imported.epic.task_counts, source.epic.task_counts);
    }
    for source in &exported.goals {
        let imported = again
            .goals
            .iter()
            .find(|goal| goal.id.as_uuid() == map[&source.id.as_uuid()])
            .unwrap();
        assert_eq!(imported.epic_counts, source.epic_counts);
    }
}

#[tokio::test]
async fn imported_actors_are_revoked_and_cannot_authenticate_or_claim() {
    let (_source, rich, exported) = rich_export().await;
    let target = setup().await;
    let project = imported(&target, &Body::from(&exported)).await;
    let map = id_map(&target, project).await;

    for actor in &exported.actors {
        let id = map[&actor.id.as_uuid()].to_string();
        let (kind, label, revoked): (String, String, i64) =
            sqlx::query_as("SELECT kind, label, revoked FROM actors WHERE id = ?1")
                .bind(&id)
                .fetch_one(target.store.pool())
                .await
                .unwrap();
        assert_eq!(
            (kind.as_str(), label.as_str(), revoked),
            (actor.kind.as_str(), actor.label.as_str(), 1)
        );
        let credentials: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM credentials WHERE actor_id = ?1")
                .bind(&id)
                .fetch_one(target.store.pool())
                .await
                .unwrap();
        assert_eq!(credentials, 0, "imported actors cannot authenticate");
    }
    let reviewer = map[&rich.reviewer.id.as_uuid()].to_string();
    let reviews: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reviews WHERE actor_id = ?1")
        .bind(&reviewer)
        .fetch_one(target.store.pool())
        .await
        .unwrap();
    assert_eq!(reviews, 1, "historical reviews keep their reviewer");

    let worker = Actor {
        id: ActorId::from_uuid(map[&rich.worker.id.as_uuid()]),
        revoked: true,
        ..rich.worker.clone()
    };
    let task = TaskId::from_uuid(map[&rich.active_task.as_uuid()]);
    let refused = target
        .store
        .claim_task(
            ctx(
                &worker,
                target.clock.now(),
                Some(task_revision(&target.store, task).await),
            ),
            project,
            task,
            ClaimInput {
                phase: ClaimPhase::Execute,
                submission_id: None,
                ttl_seconds: None,
            },
            "imported-claim",
        )
        .await;
    assert!(
        matches!(refused, Err(DomainError::Forbidden(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn import_is_owned_by_the_caller_with_events() {
    let (_source, _rich, exported) = rich_export().await;
    let target = setup().await;
    let marker = last_event_id(&target.store).await;
    let mut notices = target.store.subscribe_events();
    let project = imported(&target, &Body::from(&exported)).await;

    let rows = events_after(&target.store, marker).await;
    // The imported history lands first, in document order, then the
    // system.import events, one per resource.
    let (history, imports) = rows.split_at(exported.events.len());
    let types: Vec<&str> = history.iter().map(|row| row.1.as_str()).collect();
    let expected: Vec<&str> = exported
        .events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect();
    assert_eq!(
        types, expected,
        "the imported history comes first, in order"
    );
    for (row, event) in history.iter().zip(&exported.events) {
        assert_eq!(row.3, event.resource_revision);
        assert_eq!(row.7, event.action);
        assert_eq!(row.8, event.reason);
    }
    assert_group(
        imports,
        &[
            "project.changed",
            "goal.changed",
            "epic.changed",
            "task.changed",
            "task_type.changed",
            "dependency.changed",
            "submission.changed",
            "session.recorded",
            "document.changed",
            "review.recorded",
        ],
        false,
    );
    let resources = 1
        + exported.goals.len()
        + exported.epics.len()
        + exported.tasks.len()
        + exported.task_types.len()
        + exported.dependencies.len()
        + exported.submissions.len()
        + exported.sessions.len()
        + exported.documents.len()
        + exported.reviews.len();
    assert_eq!(imports.len(), resources, "one event per imported resource");
    let (_, _, _, _, _, actor, _, action, reason) = &imports[0];
    assert_eq!(actor, &target.owner.id.to_string());
    assert_eq!(action, "system.import");
    assert_eq!(reason, IMPORT_REASON);

    let notice = notices.try_recv().expect("subscribers hear of the import");
    assert_eq!(notice.project_id, project);
    assert_eq!(notice.last_event_id, rows.last().unwrap().0);
}

#[tokio::test]
async fn import_replays_the_same_body_and_conflicts_on_a_changed_one() {
    let (_source, _rich, exported) = rich_export().await;
    let target = setup().await;
    let body = Body::from(&exported);
    let context = ctx(&target.owner, target.clock.now(), None);

    let first = stage(&target.store, &target.owner, &body)
        .await
        .unwrap()
        .commit(&target.store, &context, "body-a")
        .await
        .unwrap();
    assert!(!first.is_replay());
    let before = footprint(&target.store).await;

    let again = stage(&target.store, &target.owner, &body)
        .await
        .unwrap()
        .commit(&target.store, &context, "body-a")
        .await
        .unwrap();
    assert!(again.is_replay());
    let (Replay::Fresh(first) | Replay::Replayed(first)) = first;
    assert_eq!(again.into_inner(), first);
    assert_eq!(
        footprint(&target.store).await,
        before,
        "a replay writes nothing"
    );

    let changed = stage(&target.store, &target.owner, &body)
        .await
        .unwrap()
        .commit(&target.store, &context, "body-b")
        .await;
    assert!(
        matches!(changed, Err(DomainError::IdempotencyConflict)),
        "{changed:?}"
    );
    // The key is checked before the body's own validity.
    let mut invalid = body.clone();
    invalid.project = None;
    let reused = stage(&target.store, &target.owner, &invalid)
        .await
        .unwrap()
        .commit(&target.store, &context, "body-c")
        .await;
    assert!(
        matches!(reused, Err(DomainError::IdempotencyConflict)),
        "{reused:?}"
    );
    assert!(staging_is_empty(&target.store));
}
