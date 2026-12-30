use shepherd_core::error::DomainError;
use shepherd_core::model as core;
use shepherd_core::queries::{ContextBundle, WorkPhase};

use crate::generated::server::api::ListWorkPhase;
use crate::generated::types as wire;

use super::{content, hierarchy, int32};

pub(crate) fn claim_phase(phase: core::ClaimPhase) -> wire::ClaimPhase {
    match phase {
        core::ClaimPhase::Plan => wire::ClaimPhase::Plan,
        core::ClaimPhase::Execute => wire::ClaimPhase::Execute,
        core::ClaimPhase::Review => wire::ClaimPhase::Review,
    }
}

pub(crate) fn claim(claim: core::Claim) -> wire::Claim {
    wire::Claim {
        id: claim.id,
        task_id: claim.task_id.as_uuid(),
        actor_id: claim.actor_id.as_uuid(),
        phase: claim_phase(claim.phase),
        submission_ids: claim
            .submission_ids
            .iter()
            .map(ToString::to_string)
            .collect(),
        acquired_at: claim.acquired_at,
        expires_at: claim.expires_at,
        status: match claim.status {
            core::ClaimStatus::Active => wire::ClaimStatus::Active,
            core::ClaimStatus::Released => wire::ClaimStatus::Released,
            core::ClaimStatus::Expired => wire::ClaimStatus::Expired,
            core::ClaimStatus::Revoked => wire::ClaimStatus::Revoked,
            core::ClaimStatus::Reported => wire::ClaimStatus::Reported,
        },
        task_revision: int32(claim.task_revision),
        plan_revision_ids: claim
            .plan_revision_ids
            .iter()
            .map(ToString::to_string)
            .collect(),
    }
}

pub(crate) fn core_claim_input(input: wire::ClaimInput) -> core::ClaimInput {
    core::ClaimInput {
        phase: match input.phase {
            wire::ClaimInputPhase::Plan => core::ClaimPhase::Plan,
            wire::ClaimInputPhase::Execute => core::ClaimPhase::Execute,
            wire::ClaimInputPhase::Review => core::ClaimPhase::Review,
        },
        submission_id: input.submission_id,
        ttl_seconds: input.ttl_seconds.map(i64::from),
    }
}

pub(crate) fn core_renew_input(input: wire::RenewInput) -> core::RenewInput {
    core::RenewInput {
        ttl_seconds: input.ttl_seconds.map(i64::from),
    }
}

pub(crate) fn core_report_input(
    input: wire::ReportInput,
) -> Result<core::ReportInput, DomainError> {
    let document_revision_ids = input
        .document_revision_ids
        .iter()
        .map(|id| {
            id.parse().map_err(|_| DomainError::Validation {
                field: "document_revision_ids",
                message: "must contain UUIDs".into(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(core::ReportInput {
        outcome: match input.outcome {
            wire::ReportInputOutcome::Succeeded => core::SessionOutcome::Succeeded,
            wire::ReportInputOutcome::Failed => core::SessionOutcome::Failed,
        },
        summary: input.summary,
        failure_reason: input.failure_reason.unwrap_or_default(),
        pull_request_url: input.pull_request_url,
        client: input.client,
        client_session_id: input.client_session_id,
        learnings: input.learnings,
        document_revision_ids,
        links: serde_json::json!(input.links),
    })
}

pub(crate) fn core_work_phase(phase: ListWorkPhase) -> WorkPhase {
    match phase {
        ListWorkPhase::Plan => WorkPhase::Plan,
        ListWorkPhase::Execute => WorkPhase::Execute,
        ListWorkPhase::Review => WorkPhase::Review,
    }
}

pub(crate) fn learning(learning: core::Learning) -> wire::Learning {
    wire::Learning {
        session_id: learning.session_id,
        task_id: learning.task_id.as_uuid(),
        actor_id: learning.actor_id.as_uuid(),
        recorded_at: learning.recorded_at,
        body: learning.body,
    }
}

/// The bundle's task and epic arrive as pre-built wire bodies (the caller's
/// eligibility views); everything else converts from the snapshot.
pub(crate) fn context_bundle(bundle: ContextBundle) -> wire::ContextBundle {
    wire::ContextBundle {
        task: hierarchy::task(bundle.task),
        epic: hierarchy::epic(bundle.epic),
        goal: hierarchy::goal(bundle.goal),
        project: hierarchy::project(bundle.project),
        selected_plan: bundle
            .selected_plan
            .into_iter()
            .map(content::document_revision)
            .collect(),
        memory: bundle
            .memory
            .into_iter()
            .map(content::document_revision)
            .collect(),
        documents: bundle
            .documents
            .into_iter()
            .map(content::document_revision)
            .collect(),
        submissions: bundle
            .submissions
            .into_iter()
            .map(content::submission)
            .collect(),
        reviews: bundle.reviews.into_iter().map(content::review).collect(),
        sessions: bundle.sessions.into_iter().map(content::session).collect(),
        epic_learnings: bundle.epic_learnings.into_iter().map(learning).collect(),
        dependencies: bundle
            .dependencies
            .into_iter()
            .map(hierarchy::dependency)
            .collect(),
        sibling_claims: bundle.sibling_claims.into_iter().map(claim).collect(),
        truncated: bundle.truncated,
        pull_request_required: bundle.pull_request_required,
        continuation_paths: bundle.continuation_paths,
    }
}

/// Events serve listHistory and the SSE frames; the wire id is the decimal
/// string form of the rowid cursor (plan/08).
pub(crate) fn event(event: core::Event) -> wire::Event {
    wire::Event {
        id: event.id.to_string(),
        project_id: event.project_id.as_uuid(),
        actor_id: event.actor_id.as_uuid(),
        command_id: event.command_id.as_uuid(),
        r#type: match event.event_type {
            core::EventType::ProjectChanged => wire::EventType::ProjectChanged,
            core::EventType::GoalChanged => wire::EventType::GoalChanged,
            core::EventType::EpicChanged => wire::EventType::EpicChanged,
            core::EventType::TaskChanged => wire::EventType::TaskChanged,
            core::EventType::TaskTypeChanged => wire::EventType::TaskTypeChanged,
            core::EventType::DependencyChanged => wire::EventType::DependencyChanged,
            core::EventType::ClaimChanged => wire::EventType::ClaimChanged,
            core::EventType::SessionRecorded => wire::EventType::SessionRecorded,
            core::EventType::DocumentChanged => wire::EventType::DocumentChanged,
            core::EventType::SubmissionChanged => wire::EventType::SubmissionChanged,
            core::EventType::ReviewRecorded => wire::EventType::ReviewRecorded,
        },
        resource_id: event.resource_id,
        resource_revision: int32(event.resource_revision),
        occurred_at: event.occurred_at,
        affected_ids: event.affected_ids.iter().map(ToString::to_string).collect(),
        action: event.action,
        reason: event.reason,
    }
}
