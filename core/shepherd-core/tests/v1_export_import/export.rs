use chrono::TimeDelta;
use shepherd_core::error::DomainError;
use shepherd_core::model::{
    Actor, Clock, Dependency, DependencyLevel, Document, DocumentRevision, Event, Goal, Project,
    ProjectId, Review, Session, Submission, TaskPhase, TaskStatus, TaskType, TextPatch,
};
use shepherd_core::portability::{ExportBatch, ExportReader, Section};
use shepherd_core::queries::{EpicView, TaskView};
use uuid::Uuid;

use crate::fixtures::*;
use crate::rich::rich_project;

#[derive(Debug, Default, Clone)]
pub struct Exported {
    pub project: Option<Project>,
    pub goals: Vec<Goal>,
    pub epics: Vec<EpicView>,
    pub tasks: Vec<TaskView>,
    pub task_types: Vec<TaskType>,
    pub dependencies: Vec<Dependency>,
    pub documents: Vec<Document>,
    pub revisions: Vec<DocumentRevision>,
    pub sessions: Vec<Session>,
    pub submissions: Vec<Submission>,
    pub reviews: Vec<Review>,
    pub actors: Vec<Actor>,
    pub events: Vec<Event>,
}

pub async fn drain(reader: &mut ExportReader, out: &mut Exported) {
    for section in Section::ALL {
        while let Some(batch) = reader.next_page(section).await.unwrap() {
            match batch {
                ExportBatch::Goals(items) => out.goals.extend(items),
                ExportBatch::Epics(items) => out.epics.extend(items),
                ExportBatch::Tasks(items) => out.tasks.extend(items),
                ExportBatch::TaskTypes(items) => out.task_types.extend(items),
                ExportBatch::Dependencies(items) => out.dependencies.extend(items),
                ExportBatch::Documents(items) => out.documents.extend(items),
                ExportBatch::DocumentRevisions(items) => out.revisions.extend(items),
                ExportBatch::Sessions(items) => out.sessions.extend(items),
                ExportBatch::Submissions(items) => out.submissions.extend(items),
                ExportBatch::Reviews(items) => out.reviews.extend(items),
                ExportBatch::Actors(items) => out.actors.extend(items),
                ExportBatch::Events(items) => out.events.extend(items),
            }
        }
    }
}

pub async fn export_all(s: &Setup, project: ProjectId) -> Exported {
    let Ok(mut reader) = s.store.begin_export(&s.owner, &project).await else {
        panic!("owner export of an existing project starts");
    };
    let mut exported = Exported {
        project: Some(reader.project().clone()),
        ..Exported::default()
    };
    drain(&mut reader, &mut exported).await;
    exported
}

#[tokio::test]
async fn verify_reads_everything_then_rewinds_to_the_first_page() {
    let s = setup().await;
    let rich = rich_project(&s).await;
    let expected = export_all(&s, rich.project).await;
    let Ok(reader) = s.store.begin_export(&s.owner, &rich.project).await else {
        panic!("export starts");
    };
    let mut reader = reader.with_page_size(1);
    reader.verify().await.unwrap();
    let mut exported = Exported {
        project: Some(reader.project().clone()),
        ..Exported::default()
    };
    drain(&mut reader, &mut exported).await;
    assert_eq!(format!("{exported:?}"), format!("{expected:?}"));
}

#[tokio::test]
async fn export_reads_one_snapshot_while_commands_write() {
    let s = setup().await;
    let project = create_project(&s, "P").await.id;
    create_goal(&s, project, "first").await;
    let second = create_goal(&s, project, "second").await;
    let Ok(reader) = s.store.begin_export(&s.owner, &project).await else {
        panic!("export starts");
    };
    let mut reader = reader.with_page_size(1);
    let mut exported = Exported::default();
    let Some(ExportBatch::Goals(first_page)) = reader.next_page(Section::Goals).await.unwrap()
    else {
        panic!("the first goal page comes first");
    };
    exported.goals.extend(first_page);

    create_goal(&s, project, "late").await;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .update_goal(
            ctx(&s.owner, s.clock.now(), Some(1)),
            project,
            second,
            TextPatch {
                title: Some("renamed".into()),
                description: None,
            },
        )
        .await
        .unwrap();
    drain(&mut reader, &mut exported).await;

    let titles: Vec<&str> = exported
        .goals
        .iter()
        .map(|goal| goal.title.as_str())
        .collect();
    assert_eq!(titles, ["first", "second"]);
    let committed = s.store.get_goal(&project, &second).await.unwrap();
    assert_eq!(committed.title, "renamed", "the concurrent write committed");
}

#[tokio::test]
async fn export_includes_archived_records_and_historical_actors() {
    let s = setup().await;
    let rich = rich_project(&s).await;
    let exported = export_all(&s, rich.project).await;

    let archived = exported
        .goals
        .iter()
        .find(|goal| goal.id == rich.archived_goal)
        .expect("archived goal exported");
    assert!(archived.archived);
    assert_eq!(archived.archive.as_ref().unwrap().reason, "parked for now");
    let blocked = exported
        .epics
        .iter()
        .find(|view| view.epic.id == rich.blocked_epic)
        .expect("blocked epic exported");
    assert_eq!(
        blocked.epic.block.as_ref().unwrap().reason,
        "waiting on a vendor"
    );
    let task = |id| {
        &exported
            .tasks
            .iter()
            .find(|view| view.task.id == id)
            .expect("task exported")
            .task
    };
    assert_eq!(task(rich.cancelled_task).status, TaskStatus::Cancelled);
    assert_eq!(task(rich.done_task).status, TaskStatus::Done);
    assert_eq!(task(rich.pending_task).phase, TaskPhase::WorkReview);

    let actor_ids: Vec<_> = exported.actors.iter().map(|actor| actor.id).collect();
    assert!(actor_ids.contains(&s.owner.id));
    assert!(actor_ids.contains(&rich.worker.id));
    let reviewer = exported
        .actors
        .iter()
        .find(|actor| actor.id == rich.reviewer.id)
        .expect("a revoked reviewer is still exported");
    assert!(reviewer.revoked);
    assert!(
        !actor_ids.contains(&rich.bystander.id),
        "actors nothing references stay out"
    );

    assert_eq!(exported.goals.len(), 2);
    assert_eq!(exported.epics.len(), 2);
    assert_eq!(exported.tasks.len(), 5);
    let levels: Vec<_> = exported.dependencies.iter().map(|dep| dep.level).collect();
    assert_eq!(levels, [DependencyLevel::Epic, DependencyLevel::Task]);
    assert_eq!(exported.documents.len(), 6);
    assert_eq!(exported.revisions.len(), 8);
    assert_eq!(exported.sessions.len(), 5);
    assert_eq!(exported.submissions.len(), 5);
    assert_eq!(exported.reviews.len(), 3);
    assert!(
        !exported.task_types.is_empty(),
        "the type registry is exported"
    );
}

#[tokio::test]
async fn export_excludes_claims_credentials_and_audit() {
    let s = setup().await;
    let rich = rich_project(&s).await;
    let exported = export_all(&s, rich.project).await;
    assert!(
        !format!("{exported:?}").contains(rich.active_claim.lease_token.as_str()),
        "lease tokens are not exported"
    );
    // Eligibility is the caller's informational snapshot and may name the
    // active claim; import recomputes it. No stored record refers to it.
    let records = format!(
        "{:?}",
        (
            &exported.goals,
            exported
                .epics
                .iter()
                .map(|view| &view.epic)
                .collect::<Vec<_>>(),
            exported
                .tasks
                .iter()
                .map(|view| (
                    &view.task,
                    &view.selected_plan_revision_ids,
                    &view.accepted_plan_submission_ids
                ))
                .collect::<Vec<_>>(),
            &exported.task_types,
            &exported.dependencies,
            &exported.documents,
            &exported.revisions,
            &exported.sessions,
            &exported.submissions,
            &exported.reviews,
            &exported.actors,
        )
    );
    assert!(
        !records.contains(&rich.active_claim.claim.id.to_string()),
        "no exported record references the active claim"
    );
    assert!(
        exported
            .tasks
            .iter()
            .any(|view| view.task.id == rich.active_task)
    );
    for claim in &rich.reported_claims {
        assert!(
            exported
                .sessions
                .iter()
                .any(|session| session.claim_id == *claim),
            "sessions keep their historical claim id"
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE project_id = ?1")
        .bind(rich.project.to_string())
        .fetch_one(s.store.pool())
        .await
        .unwrap();
    assert_eq!(
        exported.events.len() as i64,
        count,
        "the project's events are exported"
    );
    assert!(
        exported
            .events
            .windows(2)
            .all(|pair| pair[0].id < pair[1].id),
        "events export in id order"
    );
    assert!(
        exported
            .events
            .iter()
            .all(|event| event.project_id.as_uuid() == rich.project.as_uuid())
    );
}

#[tokio::test]
async fn export_is_never_truncated_beyond_graph_limits() {
    let s = setup().await;
    let project = create_project(&s, "Large").await.id;
    let goal = create_goal(&s, project, "G").await;
    let epic = create_epic(&s, project, goal, "E").await;
    let count = shepherd_core::queries::GRAPH_MAX_NODES as usize + 1;
    for index in 0..count {
        create_task_full(
            &s,
            project,
            epic.id,
            &format!("T{index}"),
            false,
            shepherd_core::model::ReviewPolicy::None,
            shepherd_core::model::ReviewPolicy::None,
        )
        .await;
    }
    let exported = export_all(&s, project).await;
    assert_eq!(exported.tasks.len(), count);
}

#[tokio::test]
async fn export_is_owner_only_and_scoped_to_one_project() {
    let s = setup().await;
    let project = create_project(&s, "P").await.id;
    create_goal(&s, project, "mine").await;
    let other = create_project(&s, "Other").await.id;
    create_goal(&s, other, "elsewhere").await;
    let worker = agent(&s, "worker").await;

    let Err(refused) = s.store.begin_export(&worker, &project).await else {
        panic!("agents cannot export");
    };
    assert!(matches!(refused, DomainError::Forbidden(_)), "{refused:?}");
    let unknown = ProjectId::from_uuid(Uuid::now_v7());
    let Err(missing) = s.store.begin_export(&s.owner, &unknown).await else {
        panic!("unknown projects cannot be exported");
    };
    assert!(matches!(missing, DomainError::NotFound), "{missing:?}");

    let exported = export_all(&s, project).await;
    let titles: Vec<&str> = exported
        .goals
        .iter()
        .map(|goal| goal.title.as_str())
        .collect();
    assert_eq!(titles, ["mine"]);
}
