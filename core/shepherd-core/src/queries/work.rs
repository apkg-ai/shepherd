use sqlx::{QueryBuilder, Row, Sqlite};

use super::{
    BY_CREATED, ListParams, Page, decode_after, effective_limit, encode_cursor, split_page,
};
use crate::error::DomainError;
use crate::model::{Actor, EpicId, ProjectId, TaskId};
use crate::queries::hierarchy::{epic_exists, filter_token, project_archived};
use crate::queries::views::TaskView;
use crate::storage::rows::{format_ts, parse_uuid};
use crate::storage::{StorageError, Store};
use crate::workflow::eligibility::{evaluate_task, load_task_snapshots};

/// Requested work phase (listWork contract); claims store the same vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkPhase {
    Plan,
    Execute,
    Review,
}

impl WorkPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkPhase::Plan => "plan",
            WorkPhase::Execute => "execute",
            WorkPhase::Review => "review",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plan" => Some(WorkPhase::Plan),
            "execute" => Some(WorkPhase::Execute),
            "review" => Some(WorkPhase::Review),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WorkFilters {
    pub epic_id: Option<EpicId>,
    pub type_key: Option<String>,
}

// The result set is caller-dependent (review policy, producer exclusion), so the
// actor joins the fingerprint: another actor replaying the cursor gets invalid_cursor.
fn work_filter(
    project: &ProjectId,
    phase: WorkPhase,
    filters: &WorkFilters,
    actor: &Actor,
) -> String {
    format!(
        "project={project}&phase={}&epic={}&type_key={}&actor={}",
        phase.as_str(),
        filter_token(filters.epic_id.as_ref()),
        filter_token(filters.type_key.as_deref()),
        actor.id,
    )
}

/// A superset of the tasks eligible for `phase`; evaluate_task stays the authority.
fn candidates(
    project: &ProjectId,
    phase: WorkPhase,
    filters: &WorkFilters,
    now_text: &str,
) -> QueryBuilder<Sqlite> {
    let mut builder =
        QueryBuilder::<Sqlite>::new("SELECT id, created_at FROM tasks WHERE project_id = ");
    builder
        .push_bind(project.to_string())
        .push(
            " AND archived = 0 AND status IN ('open', 'active') AND block_actor_id IS NULL \
             AND EXISTS (SELECT 1 FROM epics e JOIN goals g ON g.id = e.goal_id \
             WHERE e.id = tasks.epic_id AND e.archived = 0 AND e.status IN ('open', 'active') \
             AND e.block_actor_id IS NULL AND g.archived = 0) \
             AND NOT EXISTS (SELECT 1 FROM claims c WHERE c.task_id = tasks.id \
             AND c.status = 'active' AND c.expires_at > ",
        )
        .push_bind(now_text.to_string())
        .push(")");
    match phase {
        WorkPhase::Plan => {
            builder.push(" AND phase = 'planning'");
        }
        WorkPhase::Execute => {
            builder.push(
                " AND phase = 'execution' \
                 AND (planning_required = 0 OR selected_plan_revision_id IS NOT NULL) \
                 AND NOT EXISTS (SELECT 1 FROM task_dependencies d \
                 JOIN tasks p ON p.id = d.prerequisite_id \
                 WHERE d.dependent_id = tasks.id AND p.status <> 'done') \
                 AND NOT EXISTS (SELECT 1 FROM epic_dependencies d \
                 JOIN epics p ON p.id = d.prerequisite_id \
                 WHERE d.dependent_id = tasks.epic_id AND p.status <> 'done')",
            );
        }
        WorkPhase::Review => {
            builder.push(" AND phase IN ('plan_review', 'work_review')");
        }
    }
    if let Some(epic) = filters.epic_id {
        builder.push(" AND epic_id = ").push_bind(epic.to_string());
    }
    if let Some(type_key) = &filters.type_key {
        builder.push(" AND type_key = ").push_bind(type_key.clone());
    }
    builder
}

impl Store {
    /// Only currently eligible tasks for the caller and requested phase, oldest
    /// first (plan/07). Advisory: claiming rechecks eligibility.
    pub async fn list_work(
        &self,
        actor: &Actor,
        project: &ProjectId,
        phase: WorkPhase,
        filters: &WorkFilters,
        params: &ListParams,
    ) -> Result<Page<TaskView>, DomainError> {
        let limit = effective_limit(params)?;
        let mut tx = self.read_transaction().await?;
        // Route membership before cursor validity (plan/04): unknown project or epic is 404.
        let archived = project_archived(&mut tx, project).await?;
        if let Some(epic) = filters.epic_id
            && !epic_exists(&mut tx, project, &epic).await?
        {
            return Err(DomainError::NotFound);
        }
        let filter = work_filter(project, phase, filters, actor);
        let mut after = decode_after(params, "listWork", &filter)?;
        // An archived project gates every task it holds (plan/04).
        if archived {
            return Ok(Page {
                items: Vec::new(),
                next_cursor: None,
            });
        }
        let now = self.clock().now();
        let now_text = format_ts(&now);

        // The refill loop keysets over candidates while the emitted cursor anchors
        // the last returned item, so post-filter pagination stays deterministic.
        // The scan chunk stays independent of the page limit so a small page over
        // mostly-ineligible rows does not degrade into per-row snapshot loads.
        let chunk = (limit + 1).max(256);
        let mut collected: Vec<TaskView> = Vec::new();
        loop {
            let mut builder = candidates(project, phase, filters, &now_text);
            BY_CREATED.push_after(&mut builder, " AND ", &after);
            BY_CREATED.push_order(&mut builder, chunk);
            let rows = builder.build().fetch_all(&mut *tx).await?;
            let chunk_len = i64::try_from(rows.len()).expect("chunk fits in i64");
            let Some(last) = rows.last() else {
                break;
            };
            let next_after = {
                let created_at: String = last.try_get("created_at")?;
                let id: String = last.try_get("id")?;
                (created_at, id)
            };
            let mut ids = Vec::with_capacity(rows.len());
            for row in &rows {
                let id: String = row.try_get("id")?;
                ids.push(TaskId::from_uuid(parse_uuid("tasks.id", &id)?));
            }
            let mut snapshots = load_task_snapshots(&mut tx, project, &ids).await?;
            for id in &ids {
                let snapshot = snapshots
                    .remove(id)
                    .ok_or_else(|| StorageError::Corrupt(format!("tasks.id: {id}")))?;
                let eligibility = evaluate_task(&snapshot, actor, now);
                let eligible = match phase {
                    WorkPhase::Plan => eligibility.can_plan,
                    WorkPhase::Execute => eligibility.can_execute,
                    WorkPhase::Review => eligibility.can_review,
                };
                if eligible {
                    collected.push(TaskView::new(snapshot, eligibility));
                    if i64::try_from(collected.len()).expect("page fits in i64") > limit {
                        break;
                    }
                }
            }
            if i64::try_from(collected.len()).expect("page fits in i64") > limit
                || chunk_len < chunk
            {
                break;
            }
            after = Some(next_after);
        }
        tx.commit().await.map_err(StorageError::from)?;
        Ok(split_page(collected, limit, |item: &TaskView| {
            encode_cursor(
                "listWork",
                &filter,
                &format_ts(&item.task.created_at),
                &item.task.id.to_string(),
            )
        }))
    }
}

#[cfg(test)]
mod tests;
