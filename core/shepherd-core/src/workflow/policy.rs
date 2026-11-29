use crate::error::DomainError;
use crate::model::{
    ActorKind, EpicStatus, ProjectSettings, ReviewPolicy, TaskCreate, TaskPhase, TaskStatus,
};

#[derive(Debug)]
pub struct ResolvedPolicy {
    pub planning_required: bool,
    pub plan_review: ReviewPolicy,
    pub work_review: ReviewPolicy,
}

fn review_rank(policy: ReviewPolicy) -> u8 {
    match policy {
        ReviewPolicy::Human => 2,
        ReviewPolicy::Agent => 1,
        ReviewPolicy::None => 0,
    }
}

fn enforce_agent_floor(
    settings: &ProjectSettings,
    actor_kind: ActorKind,
    planning_required: bool,
    plan_review: ReviewPolicy,
    work_review: ReviewPolicy,
) -> Result<(), DomainError> {
    if actor_kind != ActorKind::Agent {
        return Ok(());
    }
    if !planning_required && settings.planning_required {
        return Err(DomainError::Forbidden(
            "agent cannot lower planning_required".into(),
        ));
    }
    if review_rank(plan_review) < review_rank(settings.plan_review) {
        return Err(DomainError::Forbidden(
            "agent cannot lower plan_review policy".into(),
        ));
    }
    if review_rank(work_review) < review_rank(settings.work_review) {
        return Err(DomainError::Forbidden(
            "agent cannot lower work_review policy".into(),
        ));
    }
    Ok(())
}

/// Resolve task policy from project defaults and creator input.
/// Agents cannot lower any field below the project default.
pub fn resolve_task_policy(
    settings: &ProjectSettings,
    actor_kind: ActorKind,
    input: &TaskCreate,
) -> Result<ResolvedPolicy, DomainError> {
    let planning_required = input
        .planning_required
        .unwrap_or(settings.planning_required);
    let plan_review = input.plan_review.unwrap_or(settings.plan_review);
    let work_review = input.work_review.unwrap_or(settings.work_review);
    enforce_agent_floor(
        settings,
        actor_kind,
        planning_required,
        plan_review,
        work_review,
    )?;
    Ok(ResolvedPolicy {
        planning_required,
        plan_review,
        work_review,
    })
}

/// Validate policy changes in an update patch. Same agent-cannot-lower rule.
pub fn validate_policy_update(
    settings: &ProjectSettings,
    actor_kind: ActorKind,
    planning_required: bool,
    plan_review: ReviewPolicy,
    work_review: ReviewPolicy,
) -> Result<(), DomainError> {
    enforce_agent_floor(
        settings,
        actor_kind,
        planning_required,
        plan_review,
        work_review,
    )
}

pub fn initial_phase(planning_required: bool) -> TaskPhase {
    if planning_required {
        TaskPhase::Planning
    } else {
        TaskPhase::Execution
    }
}

pub fn initial_status(actor_kind: ActorKind, proposal_gate: bool) -> TaskStatus {
    if actor_kind == ActorKind::Agent && proposal_gate {
        TaskStatus::Proposed
    } else {
        TaskStatus::Open
    }
}

pub fn initial_epic_status(actor_kind: ActorKind, proposal_gate: bool) -> EpicStatus {
    if actor_kind == ActorKind::Agent && proposal_gate {
        EpicStatus::Proposed
    } else {
        EpicStatus::Open
    }
}

#[cfg(test)]
mod tests;
