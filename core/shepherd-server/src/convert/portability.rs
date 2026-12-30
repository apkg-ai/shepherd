use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde_json::Value;
use shepherd_core::error::DomainError;
use shepherd_core::model as core;
use shepherd_core::portability::{ImportRecord, ImportTask, Section};
use uuid::Uuid;

use crate::generated::types as wire;

use super::hierarchy::{
    core_epic_status, core_review_policy, core_settings, core_task_phase, core_task_status,
};

/// One schema-valid ExportDocument record as core data; `section` is None
/// for the `project` member, and `pointer` locates the record in the body.
pub(crate) fn import_record(
    section: Option<Section>,
    value: Value,
    pointer: &str,
) -> Result<ImportRecord, DomainError> {
    let at = At(pointer);
    Ok(match section {
        None => ImportRecord::Project(project(at, at.decode(value)?)?),
        Some(Section::Goals) => ImportRecord::Goal(goal(at, at.decode(value)?)?),
        Some(Section::Epics) => ImportRecord::Epic(epic(at, at.decode(value)?)?),
        Some(Section::Tasks) => ImportRecord::Task(task(at, at.decode(value)?)?),
        Some(Section::TaskTypes) => ImportRecord::TaskType(task_type(at, at.decode(value)?)?),
        Some(Section::Dependencies) => ImportRecord::Dependency(dependency(at, at.decode(value)?)?),
        Some(Section::Documents) => ImportRecord::Document(document(at, at.decode(value)?)?),
        Some(Section::DocumentRevisions) => {
            ImportRecord::DocumentRevision(document_revision(at.decode(value)?))
        }
        Some(Section::Sessions) => ImportRecord::Session(session(at, at.decode(value)?)?),
        Some(Section::Submissions) => ImportRecord::Submission(submission(at, at.decode(value)?)?),
        Some(Section::Reviews) => ImportRecord::Review(review(at.decode(value)?)),
        Some(Section::Actors) => ImportRecord::Actor(actor(at.decode(value)?)),
        Some(Section::Events) => ImportRecord::Event(event(at, at.decode(value)?)?),
    })
}

#[derive(Clone, Copy)]
struct At<'p>(&'p str);

impl At<'_> {
    fn decode<T: DeserializeOwned>(self, value: Value) -> Result<T, DomainError> {
        serde_json::from_value(value)
            .map_err(|_| self.invalid("", "does not match the record schema"))
    }

    fn uuids(self, field: &str, values: &[String]) -> Result<Vec<Uuid>, DomainError> {
        values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                value
                    .parse()
                    .map_err(|_| self.invalid(&format!("/{field}/{index}"), "must be a UUID"))
            })
            .collect()
    }

    fn revision(self, value: i32) -> Result<core::Revision, DomainError> {
        core::Revision::new(i64::from(value))
            .ok_or_else(|| self.invalid("/revision", "is outside the allowed range"))
    }

    fn invalid(self, field: &str, message: &str) -> DomainError {
        DomainError::InvalidImport {
            pointer: format!("{}{field}", self.0),
            message: message.to_string(),
        }
    }
}

fn record(actor_id: Uuid, reason: String, created_at: DateTime<Utc>) -> core::LifecycleRecord {
    core::LifecycleRecord {
        actor_id: core::ActorId::from_uuid(actor_id),
        reason,
        created_at,
    }
}

fn lifecycle(records: Vec<wire::LifecycleRecord>) -> Option<core::LifecycleRecord> {
    records
        .into_iter()
        .next()
        .map(|item| record(item.actor_id, item.reason, item.created_at))
}

fn project(at: At, value: wire::Project) -> Result<core::Project, DomainError> {
    Ok(core::Project {
        id: core::ProjectId::from_uuid(value.id),
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        name: value.name,
        description: value.description,
        settings: core_settings(value.settings),
        archived: value.archived,
        epic_counts: core::Counts::ZERO,
        archive: lifecycle(value.archives),
    })
}

fn goal(at: At, value: wire::Goal) -> Result<core::Goal, DomainError> {
    Ok(core::Goal {
        id: core::GoalId::from_uuid(value.id),
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        project_id: core::ProjectId::from_uuid(value.project_id),
        title: value.title,
        description: value.description,
        archived: value.archived,
        epic_counts: core::Counts::ZERO,
        completed: value.completed,
        archive: lifecycle(value.archives),
    })
}

fn epic(at: At, value: wire::Epic) -> Result<core::Epic, DomainError> {
    Ok(core::Epic {
        id: core::EpicId::from_uuid(value.id),
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        project_id: core::ProjectId::from_uuid(value.project_id),
        goal_id: core::GoalId::from_uuid(value.goal_id),
        title: value.title,
        description: value.description,
        status: core_epic_status(value.status),
        archived: value.archived,
        task_counts: core::Counts::ZERO,
        block: value
            .blocks
            .into_iter()
            .next()
            .map(|item| record(item.actor_id, item.reason, item.created_at)),
        archive: lifecycle(value.archives),
        cancellation: lifecycle(value.cancellations),
    })
}

fn task(at: At, value: wire::Task) -> Result<ImportTask, DomainError> {
    let selected = at.uuids(
        "selected_plan_revision_ids",
        &value.selected_plan_revision_ids,
    )?;
    let accepted = at.uuids(
        "accepted_plan_submission_ids",
        &value.accepted_plan_submission_ids,
    )?;
    Ok(ImportTask {
        task: core::Task {
            id: core::TaskId::from_uuid(value.id),
            revision: at.revision(value.revision)?,
            created_at: value.created_at,
            updated_at: value.updated_at,
            project_id: core::ProjectId::from_uuid(value.project_id),
            epic_id: core::EpicId::from_uuid(value.epic_id),
            title: value.title,
            description: value.description,
            type_key: value.type_key,
            status: core_task_status(value.status),
            phase: core_task_phase(value.phase),
            planning_required: value.planning_required,
            plan_review: core_review_policy(value.plan_review),
            work_review: core_review_policy(value.work_review),
            archived: value.archived,
            attempt_count: i64::from(value.attempt_count),
            block: value
                .blocks
                .into_iter()
                .next()
                .map(|item| record(item.actor_id, item.reason, item.created_at)),
            waiver: value
                .waivers
                .into_iter()
                .next()
                .map(|item| record(item.actor_id, item.reason, item.created_at)),
            archive: lifecycle(value.archives),
            cancellation: lifecycle(value.cancellations),
        },
        selected_plan_revision_id: selected.first().copied(),
        accepted_plan_submission_id: accepted.first().copied(),
    })
}

fn task_type(at: At, value: wire::TaskType) -> Result<core::TaskType, DomainError> {
    Ok(core::TaskType {
        id: core::TaskTypeId::from_uuid(value.id),
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        project_id: core::ProjectId::from_uuid(value.project_id),
        key: value.key,
        label: value.label,
        archived: value.archived,
        builtin: value.builtin,
        requires_pull_request: value.requires_pull_request,
        runs_last: value.runs_last,
    })
}

fn dependency(at: At, value: wire::Dependency) -> Result<core::Dependency, DomainError> {
    Ok(core::Dependency {
        id: core::DependencyId::from_uuid(value.id),
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        project_id: core::ProjectId::from_uuid(value.project_id),
        level: match value.level {
            wire::DependencyLevel::Epic => core::DependencyLevel::Epic,
            wire::DependencyLevel::Task => core::DependencyLevel::Task,
        },
        dependent_id: value.dependent_id,
        prerequisite_id: value.prerequisite_id,
    })
}

fn document(at: At, value: wire::Document) -> Result<core::Document, DomainError> {
    Ok(core::Document {
        id: core::DocumentId::from_uuid(value.id),
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        project_id: core::ProjectId::from_uuid(value.project_id),
        owner_kind: match value.owner_kind {
            wire::DocumentOwnerKind::Project => core::DocumentOwnerKind::Project,
            wire::DocumentOwnerKind::Epic => core::DocumentOwnerKind::Epic,
            wire::DocumentOwnerKind::Task => core::DocumentOwnerKind::Task,
        },
        owner_id: value.owner_id,
        kind: match value.kind {
            wire::DocumentKind::Brief => core::DocumentKind::Brief,
            wire::DocumentKind::Plan => core::DocumentKind::Plan,
            wire::DocumentKind::Finding => core::DocumentKind::Finding,
            wire::DocumentKind::Handoff => core::DocumentKind::Handoff,
            wire::DocumentKind::Note => core::DocumentKind::Note,
            wire::DocumentKind::Decision => core::DocumentKind::Decision,
            wire::DocumentKind::Memory => core::DocumentKind::Memory,
        },
        title: value.title,
        latest_revision_id: core::DocumentRevisionId::from_uuid(value.latest_revision_id),
    })
}

fn document_revision(value: wire::DocumentRevision) -> core::DocumentRevision {
    core::DocumentRevision {
        id: core::DocumentRevisionId::from_uuid(value.id),
        document_id: core::DocumentId::from_uuid(value.document_id),
        number: i64::from(value.number),
        body: value.body,
        links: value.links,
        actor_id: core::ActorId::from_uuid(value.actor_id),
        created_at: value.created_at,
    }
}

fn session(at: At, value: wire::Session) -> Result<core::Session, DomainError> {
    Ok(core::Session {
        document_revision_ids: at.uuids("document_revision_ids", &value.document_revision_ids)?,
        id: value.id,
        task_id: core::TaskId::from_uuid(value.task_id),
        claim_id: value.claim_id,
        actor_id: core::ActorId::from_uuid(value.actor_id),
        phase: match value.phase {
            wire::SessionPhase::Plan => core::ClaimPhase::Plan,
            wire::SessionPhase::Execute => core::ClaimPhase::Execute,
        },
        started_at: value.started_at,
        ended_at: value.ended_at,
        outcome: match value.outcome {
            wire::SessionOutcome::Succeeded => core::SessionOutcome::Succeeded,
            wire::SessionOutcome::Failed => core::SessionOutcome::Failed,
        },
        summary: value.summary,
        failure_reason: value.failure_reason,
        pull_request_url: value.pull_request_url,
        client: value.client,
        client_session_id: value.client_session_id,
        learnings: value.learnings,
        links: Value::from(value.links),
    })
}

fn submission(at: At, value: wire::Submission) -> Result<core::Submission, DomainError> {
    Ok(core::Submission {
        document_revision_ids: at.uuids("document_revision_ids", &value.document_revision_ids)?,
        id: value.id,
        revision: at.revision(value.revision)?,
        created_at: value.created_at,
        updated_at: value.updated_at,
        task_id: core::TaskId::from_uuid(value.task_id),
        kind: match value.kind {
            wire::SubmissionKind::Plan => core::SubmissionKind::Plan,
            wire::SubmissionKind::Work => core::SubmissionKind::Work,
        },
        producer_id: core::ActorId::from_uuid(value.producer_id),
        session_id: value.session_id,
        policy: core_review_policy(value.policy),
        status: match value.status {
            wire::SubmissionStatus::Pending => core::SubmissionStatus::Pending,
            wire::SubmissionStatus::Accepted => core::SubmissionStatus::Accepted,
            wire::SubmissionStatus::Rejected => core::SubmissionStatus::Rejected,
            wire::SubmissionStatus::Withdrawn => core::SubmissionStatus::Withdrawn,
        },
        created_context_revision: i64::from(value.created_context_revision),
    })
}

fn review(value: wire::Review) -> core::Review {
    core::Review {
        id: value.id,
        submission_id: value.submission_id,
        actor_id: core::ActorId::from_uuid(value.actor_id),
        decision: match value.decision {
            wire::ReviewDecision::Approve => core::ReviewDecision::Approve,
            wire::ReviewDecision::Reject => core::ReviewDecision::Reject,
        },
        reason: value.reason,
        created_at: value.created_at,
    }
}

fn actor(value: wire::Actor) -> core::Actor {
    core::Actor {
        id: core::ActorId::from_uuid(value.id),
        kind: match value.kind {
            wire::ActorKind::Human => core::ActorKind::Human,
            wire::ActorKind::Agent => core::ActorKind::Agent,
        },
        label: value.label,
        revoked: value.revoked,
        // The wire carries no creation time; the import stamps its own.
        created_at: DateTime::UNIX_EPOCH,
    }
}

fn event(at: At, value: wire::Event) -> Result<core::Event, DomainError> {
    Ok(core::Event {
        id: value
            .id
            .parse()
            .map_err(|_| at.invalid("/id", "is outside the allowed range"))?,
        project_id: core::ProjectId::from_uuid(value.project_id),
        actor_id: core::ActorId::from_uuid(value.actor_id),
        command_id: core::CommandId::from_uuid(value.command_id),
        event_type: match value.r#type {
            wire::EventType::ProjectChanged => core::EventType::ProjectChanged,
            wire::EventType::GoalChanged => core::EventType::GoalChanged,
            wire::EventType::EpicChanged => core::EventType::EpicChanged,
            wire::EventType::TaskChanged => core::EventType::TaskChanged,
            wire::EventType::TaskTypeChanged => core::EventType::TaskTypeChanged,
            wire::EventType::DependencyChanged => core::EventType::DependencyChanged,
            wire::EventType::ClaimChanged => core::EventType::ClaimChanged,
            wire::EventType::SessionRecorded => core::EventType::SessionRecorded,
            wire::EventType::DocumentChanged => core::EventType::DocumentChanged,
            wire::EventType::SubmissionChanged => core::EventType::SubmissionChanged,
            wire::EventType::ReviewRecorded => core::EventType::ReviewRecorded,
        },
        resource_id: value.resource_id,
        resource_revision: i64::from(value.resource_revision),
        occurred_at: value.occurred_at,
        affected_ids: at.uuids("affected_ids", &value.affected_ids)?,
        action: value.action,
        reason: value.reason,
    })
}

#[cfg(test)]
mod tests;
