use std::collections::HashMap;
use std::hash::Hash;

use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::hierarchy::{EpicListFilters, TaskListFilters, list_epics, list_tasks};
use super::{ListParams, Page};
use crate::error::DomainError;
use crate::model::{Actor, Epic, EpicId, ProjectId, Task, TaskId};
use crate::storage::{StorageError, Store};
use crate::workflow::eligibility::{
    Eligibility, TaskSnapshot, evaluate_epic, evaluate_task, load_epic_snapshots,
    load_task_snapshots,
};

/// Wire view of a task: the resource plus the caller-dependent read-model
/// fields the REST contract requires on every Task body (plan/07).
#[derive(Debug, Clone)]
pub struct TaskView {
    pub task: Task,
    pub eligibility: Eligibility,
    pub selected_plan_revision_ids: Vec<Uuid>,
    pub accepted_plan_submission_ids: Vec<Uuid>,
}

#[derive(Debug, Clone)]
pub struct EpicView {
    pub epic: Epic,
    pub eligibility: Eligibility,
}

impl TaskView {
    pub(crate) fn new(snapshot: TaskSnapshot, eligibility: Eligibility) -> Self {
        Self {
            task: snapshot.task,
            eligibility,
            selected_plan_revision_ids: snapshot.selected_plan_revision_id.into_iter().collect(),
            accepted_plan_submission_ids: snapshot
                .accepted_plan_submission_id
                .into_iter()
                .collect(),
        }
    }
}

/// Views in request order within the caller's snapshot (plan/05: no per-node
/// queries); any id missing from the project is NotFound.
pub(crate) async fn task_views_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    ids: &[TaskId],
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<Vec<TaskView>, DomainError> {
    let snapshots = load_task_snapshots(conn, project, ids).await?;
    in_request_order(ids, snapshots, |snapshot| {
        let eligibility = evaluate_task(&snapshot, actor, now);
        TaskView::new(snapshot, eligibility)
    })
}

pub(crate) async fn epic_views_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    ids: &[EpicId],
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<Vec<EpicView>, DomainError> {
    let snapshots = load_epic_snapshots(conn, project, ids, now).await?;
    in_request_order(ids, snapshots, |snapshot| EpicView {
        eligibility: evaluate_epic(&snapshot, actor, now),
        epic: snapshot.epic,
    })
}

pub(crate) async fn task_view_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    id: TaskId,
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<TaskView, DomainError> {
    let mut views = task_views_in(conn, project, &[id], actor, now).await?;
    views.pop().ok_or(DomainError::NotFound)
}

pub(crate) async fn epic_view_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    id: EpicId,
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<EpicView, DomainError> {
    let mut views = epic_views_in(conn, project, &[id], actor, now).await?;
    views.pop().ok_or(DomainError::NotFound)
}

// A repeated id reuses the view built for its first occurrence.
fn in_request_order<K, S, V>(
    ids: &[K],
    mut snapshots: HashMap<K, S>,
    view: impl Fn(S) -> V,
) -> Result<Vec<V>, DomainError>
where
    K: Eq + Hash,
    V: Clone,
{
    let mut views: Vec<V> = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let next = match snapshots.remove(id) {
            Some(snapshot) => view(snapshot),
            None => match ids[..index].iter().position(|earlier| earlier == id) {
                Some(first) => views[first].clone(),
                None => return Err(DomainError::NotFound),
            },
        };
        views.push(next);
    }
    Ok(views)
}

impl Store {
    pub async fn task_view(
        &self,
        project: &ProjectId,
        task: &TaskId,
        actor: &Actor,
    ) -> Result<TaskView, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let view = task_view_in(&mut tx, project, *task, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(view)
    }

    pub async fn task_views(
        &self,
        project: &ProjectId,
        ids: &[TaskId],
        actor: &Actor,
    ) -> Result<Vec<TaskView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let views = task_views_in(&mut tx, project, ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(views)
    }

    pub async fn epic_view(
        &self,
        project: &ProjectId,
        epic: &EpicId,
        actor: &Actor,
    ) -> Result<EpicView, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let view = epic_view_in(&mut tx, project, *epic, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(view)
    }

    pub async fn epic_views(
        &self,
        project: &ProjectId,
        ids: &[EpicId],
        actor: &Actor,
    ) -> Result<Vec<EpicView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let views = epic_views_in(&mut tx, project, ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(views)
    }

    /// listTasks page with each task's caller view, from one snapshot.
    pub async fn list_task_views(
        &self,
        project: &ProjectId,
        filters: &TaskListFilters,
        params: &ListParams,
        actor: &Actor,
    ) -> Result<Page<TaskView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let page = list_tasks(&mut tx, project, filters, params).await?;
        let ids: Vec<TaskId> = page.items.iter().map(|task| task.id).collect();
        let items = task_views_in(&mut tx, project, &ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(Page {
            items,
            next_cursor: page.next_cursor,
        })
    }

    /// listEpics page with each epic's caller view, from one snapshot.
    pub async fn list_epic_views(
        &self,
        project: &ProjectId,
        filters: &EpicListFilters,
        params: &ListParams,
        actor: &Actor,
    ) -> Result<Page<EpicView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let page = list_epics(&mut tx, project, filters, params).await?;
        let ids: Vec<EpicId> = page.items.iter().map(|epic| epic.id).collect();
        let items = epic_views_in(&mut tx, project, &ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(Page {
            items,
            next_cursor: page.next_cursor,
        })
    }
}

#[cfg(test)]
mod tests;
