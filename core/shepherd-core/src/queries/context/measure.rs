// Budget measurement and deterministic fill for the context bundle. The field
// sets measured here must match the server's wire conversion.
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::error::DomainError;
use crate::model::{Counts, Goal, LifecycleRecord, Project};
use crate::queries::views::{EpicView, TaskView};
use crate::storage::StorageError;
use crate::storage::rows::format_ts;
use crate::workflow::eligibility::Eligibility;

/// Response budget in UTF-8 JSON bytes (plan/05): 256 KiB.
pub const CONTEXT_BUDGET_BYTES: usize = 262_144;

pub(super) fn measured<T: Serialize>(item: &T) -> Result<usize, DomainError> {
    Ok(serde_json::to_vec(item)
        .map_err(|err| StorageError::Corrupt(format!("context item: {err}")))?
        .len())
}

fn lifecycle_json(record: Option<&LifecycleRecord>) -> Value {
    match record {
        Some(record) => json!([{
            "actor_id": record.actor_id.to_string(),
            "reason": record.reason,
            "created_at": format_ts(&record.created_at),
        }]),
        None => json!([]),
    }
}

fn counts_json(counts: &Counts) -> Value {
    json!({
        "total": counts.total,
        "done": counts.done,
        "cancelled": counts.cancelled,
        "waived": counts.waived,
    })
}

fn eligibility_json(eligibility: &Eligibility) -> Value {
    let reasons: Vec<Value> = eligibility
        .reasons
        .iter()
        .map(|reason| {
            json!({
                "code": reason.code.as_str(),
                "resource_id": reason.resource_id.to_string(),
                "message": reason.message,
            })
        })
        .collect();
    json!({
        "can_plan": eligibility.can_plan,
        "can_execute": eligibility.can_execute,
        "can_review": eligibility.can_review,
        "reasons": reasons,
        "allowed_actions": eligibility.allowed_actions,
    })
}

fn uuid_strings(ids: &[Uuid]) -> Vec<String> {
    ids.iter().map(Uuid::to_string).collect()
}

// Wire-shaped mandatory entities as the caller sees them (core Task, Epic,
// Goal and Project carry no serde).
pub(super) fn mandatory_json(
    task_view: &TaskView,
    epic_view: &EpicView,
    goal: &Goal,
    project: &Project,
) -> Value {
    let bundle_task = &task_view.task;
    let epic = &epic_view.epic;
    let task = json!({
        "id": bundle_task.id.to_string(),
        "revision": bundle_task.revision.value(),
        "created_at": format_ts(&bundle_task.created_at),
        "updated_at": format_ts(&bundle_task.updated_at),
        "project_id": bundle_task.project_id.to_string(),
        "epic_id": bundle_task.epic_id.to_string(),
        "title": bundle_task.title,
        "description": bundle_task.description,
        "type_key": bundle_task.type_key,
        "status": bundle_task.status.as_str(),
        "phase": bundle_task.phase.as_str(),
        "planning_required": bundle_task.planning_required,
        "plan_review": bundle_task.plan_review.as_str(),
        "work_review": bundle_task.work_review.as_str(),
        "selected_plan_revision_ids": uuid_strings(&task_view.selected_plan_revision_ids),
        "accepted_plan_submission_ids": uuid_strings(&task_view.accepted_plan_submission_ids),
        "archived": bundle_task.archived,
        "blocks": lifecycle_json(bundle_task.block.as_ref()),
        "waivers": lifecycle_json(bundle_task.waiver.as_ref()),
        "attempt_count": bundle_task.attempt_count,
        "eligibility": eligibility_json(&task_view.eligibility),
        "cancellations": lifecycle_json(bundle_task.cancellation.as_ref()),
        "archives": lifecycle_json(bundle_task.archive.as_ref()),
    });
    let epic = json!({
        "id": epic.id.to_string(),
        "revision": epic.revision.value(),
        "created_at": format_ts(&epic.created_at),
        "updated_at": format_ts(&epic.updated_at),
        "project_id": epic.project_id.to_string(),
        "goal_id": epic.goal_id.to_string(),
        "title": epic.title,
        "description": epic.description,
        "status": epic.status.as_str(),
        "archived": epic.archived,
        "blocks": lifecycle_json(epic.block.as_ref()),
        "eligibility": eligibility_json(&epic_view.eligibility),
        "task_counts": counts_json(&epic.task_counts),
        "cancellations": lifecycle_json(epic.cancellation.as_ref()),
        "archives": lifecycle_json(epic.archive.as_ref()),
    });
    let goal = json!({
        "id": goal.id.to_string(),
        "revision": goal.revision.value(),
        "created_at": format_ts(&goal.created_at),
        "updated_at": format_ts(&goal.updated_at),
        "project_id": goal.project_id.to_string(),
        "title": goal.title,
        "description": goal.description,
        "archived": goal.archived,
        "epic_counts": counts_json(&goal.epic_counts),
        "completed": goal.completed,
        "archives": lifecycle_json(goal.archive.as_ref()),
    });
    let project = json!({
        "id": project.id.to_string(),
        "revision": project.revision.value(),
        "created_at": format_ts(&project.created_at),
        "updated_at": format_ts(&project.updated_at),
        "name": project.name,
        "description": project.description,
        "settings": {
            "proposal_gate": project.settings.proposal_gate,
            "planning_required": project.settings.planning_required,
            "plan_review": project.settings.plan_review.as_str(),
            "work_review": project.settings.work_review.as_str(),
            "memory": project.settings.memory,
        },
        "archived": project.archived,
        "epic_counts": counts_json(&project.epic_counts),
        "archives": lifecycle_json(project.archive.as_ref()),
    });
    // Full bundle skeleton: section keys, flag and paths cost bytes too.
    json!({
        "task": task,
        "epic": epic,
        "goal": goal,
        "project": project,
        "selected_plan": [],
        "memory": [],
        "documents": [],
        "submissions": [],
        "reviews": [],
        "sessions": [],
        "epic_learnings": [],
        "dependencies": [],
        "sibling_claims": [],
        "truncated": false,
        "pull_request_required": false,
        "continuation_paths": [],
    })
}

// Deterministic item-level fill in fixed section priority: the first item that
// does not fit closes its section and every lower-priority one (plan/05).
pub(super) struct BudgetFill {
    pub(super) remaining: usize,
    pub(super) open: bool,
    pub(super) truncated: bool,
    pub(super) continuation_paths: Vec<String>,
}

impl BudgetFill {
    pub(super) fn take<T: Serialize>(
        &mut self,
        rows: Vec<T>,
        cap: usize,
        paths: &[String],
    ) -> Result<Vec<T>, DomainError> {
        let mut rows = rows;
        let mut cut = rows.len() > cap;
        rows.truncate(cap);
        let mut kept = Vec::with_capacity(rows.len());
        for item in rows {
            if !self.open {
                cut = true;
                break;
            }
            let cost = measured(&item)? + 1;
            if cost > self.remaining {
                self.open = false;
                cut = true;
                break;
            }
            self.remaining -= cost;
            kept.push(item);
        }
        if cut {
            self.truncated = true;
            for path in paths {
                if !self.continuation_paths.contains(path) {
                    self.continuation_paths.push(path.clone());
                }
            }
        }
        Ok(kept)
    }
}

#[cfg(test)]
mod tests;
