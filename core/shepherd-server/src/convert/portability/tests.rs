use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use shepherd_core::model as core;
use shepherd_core::portability::{ImportRecord, Section};
use shepherd_core::queries::{EpicView, TaskView};
use shepherd_core::workflow::eligibility::Eligibility;
use uuid::Uuid;

use super::import_record;
use crate::convert::{content, hierarchy, wire_actor};

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::UNIX_EPOCH + TimeDelta::seconds(1_800_000_000 + seconds)
}

fn id() -> Uuid {
    Uuid::now_v7()
}

fn record(reason: &str, seconds: i64) -> Option<core::LifecycleRecord> {
    Some(core::LifecycleRecord {
        actor_id: core::ActorId::from_uuid(id()),
        reason: reason.into(),
        created_at: at(seconds),
    })
}

fn revision(value: i64) -> core::Revision {
    core::Revision::new(value).unwrap()
}

fn eligibility() -> Eligibility {
    Eligibility {
        can_plan: false,
        can_execute: false,
        can_review: false,
        reasons: Vec::new(),
        allowed_actions: Vec::new(),
    }
}

/// The record an export of `wire` imports as.
fn back(section: Option<Section>, wire: impl Serialize) -> ImportRecord {
    let value: Value = serde_json::to_value(wire).unwrap();
    import_record(section, value, "/x").unwrap()
}

#[test]
fn hierarchy_records_survive_export_then_import() {
    let project = core::Project {
        id: core::ProjectId::from_uuid(id()),
        revision: revision(4),
        created_at: at(1),
        updated_at: at(2),
        name: "Portable".into(),
        description: "every field set".into(),
        settings: core::ProjectSettings {
            proposal_gate: false,
            planning_required: true,
            plan_review: core::ReviewPolicy::Agent,
            work_review: core::ReviewPolicy::None,
            memory: true,
        },
        archived: true,
        epic_counts: core::Counts::ZERO,
        archive: record("archived", 3),
    };
    let ImportRecord::Project(imported) = back(None, hierarchy::project(project.clone())) else {
        panic!("a project");
    };
    assert_eq!(imported, project);

    let goal = core::Goal {
        id: core::GoalId::from_uuid(id()),
        revision: revision(2),
        created_at: at(4),
        updated_at: at(5),
        project_id: project.id,
        title: "Ship".into(),
        description: "goal".into(),
        archived: true,
        epic_counts: core::Counts::ZERO,
        completed: true,
        archive: record("parked", 6),
    };
    let ImportRecord::Goal(imported) = back(Some(Section::Goals), hierarchy::goal(goal.clone()))
    else {
        panic!("a goal");
    };
    assert_eq!(imported, goal);

    for status in [
        core::EpicStatus::Proposed,
        core::EpicStatus::Open,
        core::EpicStatus::Active,
        core::EpicStatus::Done,
        core::EpicStatus::Cancelled,
    ] {
        let epic = core::Epic {
            id: core::EpicId::from_uuid(id()),
            revision: revision(3),
            created_at: at(7),
            updated_at: at(8),
            project_id: project.id,
            goal_id: goal.id,
            title: "Build".into(),
            description: "epic".into(),
            status,
            archived: true,
            task_counts: core::Counts::ZERO,
            block: record("blocked", 9),
            archive: record("archived", 10),
            cancellation: record("cancelled", 11),
        };
        let view = EpicView {
            epic: epic.clone(),
            eligibility: eligibility(),
        };
        let ImportRecord::Epic(imported) = back(Some(Section::Epics), hierarchy::epic(view)) else {
            panic!("an epic");
        };
        assert_eq!(imported, epic);
    }
}

#[test]
fn tasks_keep_their_state_and_plan_links() {
    let phases = [
        core::TaskPhase::Planning,
        core::TaskPhase::PlanReview,
        core::TaskPhase::Execution,
        core::TaskPhase::WorkReview,
        core::TaskPhase::Complete,
    ];
    let statuses = [
        core::TaskStatus::Proposed,
        core::TaskStatus::Open,
        core::TaskStatus::Active,
        core::TaskStatus::Done,
        core::TaskStatus::Cancelled,
    ];
    for (phase, status) in phases.into_iter().zip(statuses) {
        let task = core::Task {
            id: core::TaskId::from_uuid(id()),
            revision: revision(6),
            created_at: at(12),
            updated_at: at(13),
            project_id: core::ProjectId::from_uuid(id()),
            epic_id: core::EpicId::from_uuid(id()),
            title: "Task".into(),
            description: "task".into(),
            type_key: "research".into(),
            status,
            phase,
            planning_required: true,
            plan_review: core::ReviewPolicy::Human,
            work_review: core::ReviewPolicy::Agent,
            archived: true,
            attempt_count: 3,
            block: record("blocked", 14),
            waiver: record("waived", 15),
            archive: record("archived", 16),
            cancellation: record("cancelled", 17),
        };
        let (selected, accepted) = (id(), id());
        let view = TaskView {
            task: task.clone(),
            eligibility: eligibility(),
            selected_plan_revision_ids: vec![selected],
            accepted_plan_submission_ids: vec![accepted],
        };
        let ImportRecord::Task(imported) = back(Some(Section::Tasks), hierarchy::task(view)) else {
            panic!("a task");
        };
        assert_eq!(imported.task, task);
        assert_eq!(imported.selected_plan_revision_id, Some(selected));
        assert_eq!(imported.accepted_plan_submission_id, Some(accepted));
    }
}

#[test]
fn registry_and_dependency_records_survive_export_then_import() {
    let task_type = core::TaskType {
        id: core::TaskTypeId::from_uuid(id()),
        revision: revision(2),
        created_at: at(18),
        updated_at: at(19),
        project_id: core::ProjectId::from_uuid(id()),
        key: "tour_pass".into(),
        label: "Tour pass".into(),
        archived: true,
        builtin: true,
        requires_pull_request: false,
        runs_last: false,
    };
    let section = Some(Section::TaskTypes);
    let ImportRecord::TaskType(imported) = back(section, hierarchy::task_type(task_type.clone()))
    else {
        panic!("a task type");
    };
    assert_eq!(imported, task_type);

    for level in [core::DependencyLevel::Epic, core::DependencyLevel::Task] {
        let dependency = core::Dependency {
            id: core::DependencyId::from_uuid(id()),
            revision: revision(1),
            created_at: at(20),
            updated_at: at(21),
            project_id: task_type.project_id,
            level,
            dependent_id: id(),
            prerequisite_id: id(),
        };
        let section = Some(Section::Dependencies);
        let ImportRecord::Dependency(imported) =
            back(section, hierarchy::dependency(dependency.clone()))
        else {
            panic!("a dependency");
        };
        assert_eq!(imported, dependency);
    }
}

#[test]
fn documents_and_revisions_survive_export_then_import() {
    let owners = [
        core::DocumentOwnerKind::Project,
        core::DocumentOwnerKind::Epic,
        core::DocumentOwnerKind::Task,
    ];
    let kinds = [
        core::DocumentKind::Brief,
        core::DocumentKind::Plan,
        core::DocumentKind::Finding,
        core::DocumentKind::Handoff,
        core::DocumentKind::Note,
        core::DocumentKind::Decision,
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        let document = core::Document {
            id: core::DocumentId::from_uuid(id()),
            revision: revision(2),
            created_at: at(22),
            updated_at: at(23),
            project_id: core::ProjectId::from_uuid(id()),
            owner_kind: owners[index % owners.len()],
            owner_id: id(),
            kind,
            title: "Doc".into(),
            latest_revision_id: core::DocumentRevisionId::from_uuid(id()),
        };
        let section = Some(Section::Documents);
        let ImportRecord::Document(imported) = back(section, content::document(document.clone()))
        else {
            panic!("a document");
        };
        assert_eq!(imported, document);
    }

    let revision = core::DocumentRevision {
        id: core::DocumentRevisionId::from_uuid(id()),
        document_id: core::DocumentId::from_uuid(id()),
        number: 2,
        body: "second draft".into(),
        links: vec!["https://example.com/spec".into()],
        actor_id: core::ActorId::from_uuid(id()),
        created_at: at(24),
    };
    let section = Some(Section::DocumentRevisions);
    let ImportRecord::DocumentRevision(imported) =
        back(section, content::document_revision(revision.clone()))
    else {
        panic!("a revision");
    };
    assert_eq!(imported, revision);
}

#[test]
fn work_records_survive_export_then_import() {
    let phases = [core::ClaimPhase::Plan, core::ClaimPhase::Execute];
    let outcomes = [
        core::SessionOutcome::Succeeded,
        core::SessionOutcome::Failed,
    ];
    for (phase, outcome) in phases.into_iter().zip(outcomes) {
        let session = core::Session {
            id: id(),
            task_id: core::TaskId::from_uuid(id()),
            claim_id: id(),
            actor_id: core::ActorId::from_uuid(id()),
            phase,
            started_at: at(25),
            ended_at: at(26),
            outcome,
            summary: "done".into(),
            failure_reason: "flaky".into(),
            pull_request_url: String::new(),
            client: String::new(),
            client_session_id: String::new(),
            learnings: String::new(),
            document_revision_ids: vec![id(), id()],
            links: json!(["https://example.com/run"]),
        };
        let section = Some(Section::Sessions);
        let ImportRecord::Session(imported) = back(section, content::session(session.clone()))
        else {
            panic!("a session");
        };
        assert_eq!(imported, session);
    }

    let statuses = [
        core::SubmissionStatus::Pending,
        core::SubmissionStatus::Accepted,
        core::SubmissionStatus::Rejected,
        core::SubmissionStatus::Withdrawn,
    ];
    let kinds = [core::SubmissionKind::Plan, core::SubmissionKind::Work];
    for (index, status) in statuses.into_iter().enumerate() {
        let submission = core::Submission {
            id: id(),
            revision: revision(3),
            created_at: at(27),
            updated_at: at(28),
            task_id: core::TaskId::from_uuid(id()),
            kind: kinds[index % kinds.len()],
            producer_id: core::ActorId::from_uuid(id()),
            document_revision_ids: vec![id()],
            session_id: id(),
            policy: core::ReviewPolicy::Agent,
            status,
            created_context_revision: 7,
        };
        let section = Some(Section::Submissions);
        let ImportRecord::Submission(imported) =
            back(section, content::submission(submission.clone()))
        else {
            panic!("a submission");
        };
        assert_eq!(imported, submission);
    }

    for decision in [core::ReviewDecision::Approve, core::ReviewDecision::Reject] {
        let review = core::Review {
            id: id(),
            submission_id: id(),
            actor_id: core::ActorId::from_uuid(id()),
            decision,
            reason: "checked".into(),
            created_at: at(29),
        };
        let section = Some(Section::Reviews);
        let ImportRecord::Review(imported) = back(section, content::review(review.clone())) else {
            panic!("a review");
        };
        assert_eq!(imported, review);
    }

    for kind in [core::ActorKind::Human, core::ActorKind::Agent] {
        let actor = core::Actor {
            id: core::ActorId::from_uuid(id()),
            kind,
            label: "Reviewer".into(),
            revoked: true,
            created_at: DateTime::UNIX_EPOCH,
        };
        let ImportRecord::Actor(imported) = back(Some(Section::Actors), wire_actor(&actor)) else {
            panic!("an actor");
        };
        assert_eq!(imported, actor);
    }
}

#[test]
fn invalid_values_point_at_their_field() {
    let task = serde_json::to_value(hierarchy::task(TaskView {
        task: core::Task {
            id: core::TaskId::from_uuid(id()),
            revision: revision(1),
            created_at: at(30),
            updated_at: at(30),
            project_id: core::ProjectId::from_uuid(id()),
            epic_id: core::EpicId::from_uuid(id()),
            title: "Task".into(),
            description: String::new(),
            type_key: "code".into(),
            status: core::TaskStatus::Open,
            phase: core::TaskPhase::Execution,
            planning_required: false,
            plan_review: core::ReviewPolicy::Human,
            work_review: core::ReviewPolicy::Human,
            archived: false,
            attempt_count: 0,
            block: None,
            waiver: None,
            archive: None,
            cancellation: None,
        },
        eligibility: eligibility(),
        selected_plan_revision_ids: Vec::new(),
        accepted_plan_submission_ids: Vec::new(),
    }))
    .unwrap();
    let cases = [
        (
            "selected_plan_revision_ids",
            json!(["not-a-uuid"]),
            "/tasks/4/selected_plan_revision_ids/0",
        ),
        ("revision", json!(0), "/tasks/4/revision"),
    ];
    for (field, value, expected) in cases {
        let mut invalid = task.clone();
        invalid[field] = value;
        match import_record(Some(Section::Tasks), invalid, "/tasks/4") {
            Err(shepherd_core::error::DomainError::InvalidImport { pointer, .. }) => {
                assert_eq!(pointer, expected);
            }
            other => panic!("{field}: expected an invalid import, got {other:?}"),
        }
    }
}
