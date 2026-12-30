use std::sync::atomic::Ordering;

use shepherd_core::error::DomainError;
use shepherd_core::model::{
    ActorId, Clock, DependencyId, DocumentId, DocumentKind, DocumentOwner, DocumentOwnerKind,
    EpicId, EpicStatus, EventType, LifecycleRecord, ProjectCreate, ProjectId, ProjectSettings,
    ReviewDecision, ReviewPolicy,
};
use shepherd_core::portability::Section;
use shepherd_core::storage::failpoint;
use uuid::Uuid;

use crate::export::{Exported, export_all};
use crate::fixtures::*;
use crate::importing::*;
use crate::rich::{Rich, rich_project};

struct Case {
    name: &'static str,
    body: Body,
    pointers: Vec<String>,
    message: &'static str,
}

fn case(name: &'static str, body: Body, pointer: String, message: &'static str) -> Case {
    Case {
        name,
        body,
        pointers: vec![pointer],
        message,
    }
}

fn edited(base: &Exported, edit: impl FnOnce(&mut Exported)) -> Body {
    let mut exported = base.clone();
    edit(&mut exported);
    Body::from(&exported)
}

fn random() -> Uuid {
    Uuid::now_v7()
}

fn cases(e: &Exported, rich: &Rich) -> Vec<Case> {
    let task = |id| e.tasks.iter().position(|view| view.task.id == id).unwrap();
    let epic = |id| e.epics.iter().position(|view| view.epic.id == id).unwrap();
    let build = e
        .epics
        .iter()
        .position(|view| view.epic.id != rich.blocked_epic)
        .unwrap();
    let document = |kind| e.documents.iter().position(|doc| doc.kind == kind).unwrap();
    let brief = document(DocumentKind::Brief);
    let review_of = |policy: ReviewPolicy, decision: ReviewDecision| {
        e.reviews
            .iter()
            .position(|review| {
                review.decision == decision
                    && e.submissions.iter().any(|submission| {
                        submission.id == review.submission_id && submission.policy == policy
                    })
            })
            .unwrap()
    };
    let agent_review = review_of(ReviewPolicy::Agent, ReviewDecision::Approve);
    let rejected_plan = review_of(ReviewPolicy::Human, ReviewDecision::Reject);
    let submission_of = |review: usize| {
        e.submissions
            .iter()
            .position(|submission| submission.id == e.reviews[review].submission_id)
            .unwrap()
    };
    let pending_work = e
        .submissions
        .iter()
        .position(|submission| submission.task_id == rich.pending_task)
        .unwrap();
    let done_session = e
        .sessions
        .iter()
        .find(|session| session.task_id == rich.done_task)
        .unwrap()
        .id;
    let first_open = e
        .tasks
        .iter()
        .position(|view| !view.task.status.is_terminal())
        .unwrap();
    let lifecycle = LifecycleRecord {
        actor_id: e.actors[0].id,
        reason: "dropped".into(),
        created_at: e.epics[build].epic.created_at,
    };
    let actors = |id| -> usize {
        e.reviews
            .iter()
            .position(|review| review.actor_id == id)
            .unwrap()
    };
    let reviewer_review = actors(rich.reviewer.id);
    let revisions = e.sessions[0].document_revision_ids.len();
    let task_event = e
        .events
        .iter()
        .position(|event| event.event_type == EventType::TaskChanged)
        .unwrap();
    let project_event = e
        .events
        .iter()
        .position(|event| event.event_type == EventType::ProjectChanged)
        .unwrap();

    let mut missing_section = Body::from(e);
    missing_section
        .sections
        .retain(|(section, _)| *section != Section::Reviews);
    let mut missing_events = Body::from(e);
    missing_events
        .sections
        .retain(|(section, _)| *section != Section::Events);
    let mut missing_project = Body::from(e);
    missing_project.project = None;
    let mut missing_version = Body::from(e);
    missing_version.version = None;
    let mut repeated_section = Body::from(e);
    repeated_section.sections.push((Section::Goals, Vec::new()));

    vec![
        case(
            "missing version",
            missing_version,
            "/version".into(),
            "is required",
        ),
        case(
            "missing project",
            missing_project,
            "/project".into(),
            "is required",
        ),
        case(
            "missing section",
            missing_section,
            "/reviews".into(),
            "is required",
        ),
        case(
            "missing events",
            missing_events,
            "/events".into(),
            "is required",
        ),
        case(
            "repeated section",
            repeated_section,
            "/goals".into(),
            "more than once",
        ),
        case(
            "duplicate id",
            edited(e, |x| x.goals.push(x.goals[0].clone())),
            "/goals/2/id".into(),
            "repeats the id",
        ),
        case(
            "claim id reuses a record id",
            edited(e, |x| x.sessions[0].claim_id = x.goals[0].id.as_uuid()),
            "/sessions/0/claim_id".into(),
            "repeats the id",
        ),
        case(
            "schema invariant",
            edited(e, |x| x.goals[0].archived = !x.goals[0].archived),
            "/goals/0".into(),
            "CHECK constraint failed",
        ),
        case(
            "second review of one submission",
            edited(e, |x| {
                let mut copy = x.reviews[0].clone();
                copy.id = random();
                x.reviews.push(copy);
            }),
            format!("/reviews/{}", e.reviews.len()),
            "UNIQUE constraint failed",
        ),
        case(
            "foreign project",
            edited(e, |x| {
                x.goals[0].project_id = ProjectId::from_uuid(random())
            }),
            "/goals/0/project_id".into(),
            "exported project's id",
        ),
        case(
            "dangling reference",
            edited(e, |x| {
                x.tasks[task(rich.done_task)].task.epic_id = EpicId::from_uuid(random());
            }),
            format!("/tasks/{}/epic_id", task(rich.done_task)),
            "must name a record in epics",
        ),
        case(
            "missing historical actor",
            edited(e, |x| x.actors.retain(|actor| actor.id != rich.reviewer.id)),
            format!("/reviews/{reviewer_review}/actor_id"),
            "must name a record in actors",
        ),
        case(
            "owner of the wrong kind",
            edited(e, |x| {
                let finding = document(DocumentKind::Finding);
                x.documents[finding].owner_id = x.epics[build].epic.id.as_uuid();
            }),
            format!("/documents/{}/owner_id", document(DocumentKind::Finding)),
            "owner_kind",
        ),
        case(
            "dangling revision in a list",
            edited(e, |x| x.sessions[0].document_revision_ids.push(random())),
            format!("/sessions/0/document_revision_ids/{revisions}"),
            "must name a record in document_revisions",
        ),
        case(
            "unknown task type",
            edited(e, |x| x.tasks[0].task.type_key = "unregistered".into()),
            "/tasks/0/type_key".into(),
            "task_types",
        ),
        case(
            "dependency across goals",
            edited(e, |x| {
                x.epics[epic(rich.blocked_epic)].epic.goal_id = rich.archived_goal;
            }),
            "/dependencies/0/prerequisite_id".into(),
            "inside one goal",
        ),
        Case {
            name: "dependency cycle",
            body: edited(e, |x| {
                let mut back = x.dependencies[0].clone();
                back.id = DependencyId::from_uuid(random());
                (back.dependent_id, back.prerequisite_id) =
                    (back.prerequisite_id, back.dependent_id);
                x.dependencies.push(back);
            }),
            pointers: vec![
                "/dependencies/0/prerequisite_id".into(),
                format!("/dependencies/{}/prerequisite_id", e.dependencies.len()),
            ],
            message: "cycle",
        },
        case(
            "revision numbering gap",
            edited(e, |x| {
                let latest = x.documents[brief].latest_revision_id;
                let revision = x.revisions.iter_mut().find(|r| r.id == latest).unwrap();
                revision.number += 1;
            }),
            format!("/documents/{brief}/latest_revision_id"),
            "without gaps",
        ),
        case(
            "latest is not the newest revision",
            edited(e, |x| {
                let doc = x.documents[brief].id;
                let first = x
                    .revisions
                    .iter()
                    .find(|r| r.document_id == doc && r.number == 1)
                    .unwrap();
                x.documents[brief].latest_revision_id = first.id;
            }),
            format!("/documents/{brief}/latest_revision_id"),
            "highest-numbered",
        ),
        case(
            "selected plan is not a plan",
            edited(e, |x| {
                let finding = x.documents[document(DocumentKind::Finding)].latest_revision_id;
                x.tasks[task(rich.done_task)].selected_plan_revision_ids = vec![finding.as_uuid()];
            }),
            format!(
                "/tasks/{}/selected_plan_revision_ids/0",
                task(rich.done_task)
            ),
            "plan document",
        ),
        case(
            "accepted plan was rejected",
            edited(e, |x| {
                let rejected = x.reviews[rejected_plan].submission_id;
                x.tasks[task(rich.done_task)].accepted_plan_submission_ids = vec![rejected];
            }),
            format!(
                "/tasks/{}/accepted_plan_submission_ids/0",
                task(rich.done_task)
            ),
            "accepted plan submission",
        ),
        case(
            "submission cites another task's session",
            edited(e, |x| x.submissions[pending_work].session_id = done_session),
            format!("/submissions/{pending_work}/session_id"),
            "same task",
        ),
        case(
            "review under policy none",
            edited(e, |x| {
                x.submissions[submission_of(agent_review)].policy = ReviewPolicy::None
            }),
            format!("/reviews/{agent_review}/submission_id"),
            "policy none",
        ),
        case(
            "decision contradicts status",
            edited(e, |x| {
                x.reviews[rejected_plan].decision = ReviewDecision::Approve
            }),
            format!("/reviews/{rejected_plan}/decision"),
            "status",
        ),
        case(
            "reviewer kind contradicts policy",
            edited(e, |x| {
                x.submissions[submission_of(agent_review)].policy = ReviewPolicy::Human
            }),
            format!("/reviews/{agent_review}/actor_id"),
            "kind",
        ),
        case(
            "producer reviews own agent work",
            edited(e, |x| x.reviews[agent_review].actor_id = rich.worker.id),
            format!("/reviews/{agent_review}/actor_id"),
            "producer",
        ),
        case(
            "cancelled epic holds open work",
            edited(e, |x| {
                x.epics[build].epic.status = EpicStatus::Cancelled;
                x.epics[build].epic.cancellation = Some(lifecycle.clone());
            }),
            format!("/tasks/{first_open}/status"),
            "unfinished tasks",
        ),
        case(
            "done epic never completed",
            edited(e, |x| {
                x.epics[epic(rich.blocked_epic)].epic.status = EpicStatus::Done;
                x.tasks[task(rich.cancelled_task)].task.epic_id = rich.blocked_epic;
            }),
            format!("/epics/{}/status", epic(rich.blocked_epic)),
            "done or waived",
        ),
        case(
            "event names an unlisted actor",
            edited(e, |x| x.events[0].actor_id = ActorId::from_uuid(random())),
            "/events/0/actor_id".into(),
            "must name a record in actors",
        ),
        case(
            "event names a foreign project",
            edited(e, |x| {
                x.events[0].project_id = ProjectId::from_uuid(random())
            }),
            "/events/0/project_id".into(),
            "must be the exported project's id",
        ),
        case(
            "event resource is another type's record",
            edited(e, |x| {
                x.events[task_event].resource_id = x.goals[0].id.as_uuid()
            }),
            format!("/events/{task_event}/resource_id"),
            "must name a record of the event's type",
        ),
        case(
            "project event names a random resource",
            edited(e, |x| x.events[project_event].resource_id = random()),
            format!("/events/{project_event}/resource_id"),
            "must be the exported project's id",
        ),
    ]
}

#[tokio::test]
async fn invalid_imports_are_rejected_and_create_nothing() {
    let source = setup().await;
    let rich = rich_project(&source).await;
    let exported = export_all(&source, rich.project).await;
    let target = setup().await;
    let before = footprint(&target.store).await;

    for case in cases(&exported, &rich) {
        let outcome = import(&target, &case.body).await;
        let Err(DomainError::InvalidImport { pointer, message }) = outcome else {
            panic!("{}: expected invalid_import, got {outcome:?}", case.name);
        };
        assert!(
            case.pointers.contains(&pointer),
            "{}: pointer {pointer}, expected {:?}",
            case.name,
            case.pointers
        );
        assert!(
            message.contains(case.message),
            "{}: message {message:?}",
            case.name
        );
        assert_eq!(footprint(&target.store).await, before, "{}", case.name);
        assert!(staging_is_empty(&target.store), "{}", case.name);
    }
    imported(&target, &Body::from(&exported)).await;
}

#[tokio::test]
async fn memory_documents_break_the_staging_schema() {
    let source = setup().await;
    let project = source
        .store
        .create_project(
            ctx(&source.owner, source.clock.now(), None),
            ProjectCreate {
                name: "Memory".to_string(),
                settings: Some(ProjectSettings {
                    memory: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    let goal = create_goal(&source, project, "G").await;
    let epic = create_epic(&source, project, goal, "E").await;
    create_document(
        &source,
        project,
        DocumentOwner::Project(project),
        DocumentKind::Memory,
        "m",
    )
    .await;
    let exported = export_all(&source, project).await;
    let index = exported.documents.len();
    let memory = exported
        .documents
        .iter()
        .find(|doc| doc.kind == DocumentKind::Memory)
        .unwrap()
        .clone();

    let mut second = exported.clone();
    let mut doc = memory.clone();
    doc.id = DocumentId::from_uuid(random());
    second.documents.push(doc);

    let mut epic_owned = exported.clone();
    let mut doc = memory.clone();
    doc.id = DocumentId::from_uuid(random());
    doc.owner_kind = DocumentOwnerKind::Epic;
    doc.owner_id = epic.id.as_uuid();
    epic_owned.documents.push(doc);

    let mut foreign_owner = exported.clone();
    let mut doc = memory.clone();
    doc.id = DocumentId::from_uuid(random());
    doc.owner_id = random();
    foreign_owner.documents.push(doc);

    let target = setup().await;
    let before = footprint(&target.store).await;
    for (name, body, expected) in [
        (
            "a second memory document",
            second,
            "UNIQUE constraint failed",
        ),
        (
            "a memory document owned by an epic",
            epic_owned,
            "CHECK constraint failed",
        ),
        (
            "a memory document with a foreign owner_id",
            foreign_owner,
            "CHECK constraint failed",
        ),
    ] {
        let Err(DomainError::InvalidImport { pointer, message }) =
            import(&target, &Body::from(&body)).await
        else {
            panic!("{name}: expected invalid_import");
        };
        assert_eq!(pointer, format!("/documents/{index}"), "{name}");
        assert!(message.contains(expected), "{name}: message {message:?}");
        assert_eq!(footprint(&target.store).await, before, "{name}");
        assert!(staging_is_empty(&target.store), "{name}");
    }
    imported(&target, &Body::from(&exported)).await;
}

#[tokio::test]
async fn import_rejects_every_version_but_2_0_0() {
    let s = setup().await;
    let project = create_project(&s, "P").await.id;
    let exported = export_all(&s, project).await;
    for version in ["1.0.0", "2.0.1", "2.0", "", "2.0.0 ", "v2.0.0"] {
        let body = Body {
            version: Some(version.into()),
            ..Body::from(&exported)
        };
        let Err(DomainError::InvalidImport { pointer, message }) = import(&s, &body).await else {
            panic!("version {version:?} must be refused");
        };
        assert_eq!(pointer, "/version");
        assert!(message.contains("2.0.0"), "{message}");
    }
    imported(&s, &Body::from(&exported)).await;
}

#[tokio::test]
async fn agents_cannot_import() {
    let s = setup().await;
    let worker = agent(&s, "worker").await;
    let refused = s.store.begin_import(&worker).await;
    assert!(matches!(refused, Err(DomainError::Forbidden(_))));
    assert!(staging_is_empty(&s.store));
}

#[tokio::test]
async fn failure_during_merge_commits_nothing() {
    let source = setup().await;
    let rich = rich_project(&source).await;
    let exported = export_all(&source, rich.project).await;
    let target = setup().await;
    let before = footprint(&target.store).await;

    target
        .store
        .failpoint
        .store(failpoint::IMPORT_MERGE, Ordering::Relaxed);
    let failed = import(&target, &Body::from(&exported)).await;
    assert!(failed.is_err(), "the failpoint aborts the merge");
    assert_eq!(footprint(&target.store).await, before);
    assert!(staging_is_empty(&target.store));

    target.store.failpoint.store(0, Ordering::Relaxed);
    imported(&target, &Body::from(&exported)).await;
}

#[tokio::test]
async fn staging_exhaustion_is_insufficient_storage_and_cleans_up() {
    let s = setup().await;
    let project = create_project(&s, "P").await.id;
    create_goal(&s, project, "G").await;
    let mut exported = export_all(&s, project).await;
    exported.goals[0].description = "x".repeat(1 << 20);
    let before = footprint(&s.store).await;

    let mut staging = s.store.begin_import(&s.owner).await.unwrap();
    staging.limit_pages(1).await.unwrap();
    let body = Body::from(&exported);
    staging.add(0, body.project.clone().unwrap()).await.unwrap();
    let mut failure = None;
    'records: for (_, records) in &body.sections {
        for (index, record) in records.iter().enumerate() {
            if let Err(err) = staging.add(index, record.clone()).await {
                failure = Some(err);
                break 'records;
            }
        }
    }
    let err = failure.expect("the capped staging database fills up");
    assert_eq!(err.code(), "insufficient_storage", "{err:?}");
    drop(staging);
    assert!(staging_is_empty(&s.store));
    assert_eq!(footprint(&s.store).await, before);
}

#[tokio::test]
async fn crashed_imports_are_swept_when_the_store_opens() {
    let s = setup().await;
    let staging = s.store.staging_dir().to_path_buf();
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join("import-crashed.db"), b"partial").unwrap();
    std::fs::write(staging.join("unrelated.txt"), b"kept").unwrap();
    s.store.close().await;

    let reopened = open_store(&s.dir, s.clock.clone()).await;
    assert!(!staging.join("import-crashed.db").exists());
    assert!(
        staging.join("unrelated.txt").exists(),
        "only staging files are swept"
    );
    reopened.close().await;
}
