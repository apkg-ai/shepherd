use super::{
    CommandContext, CommandResult, PendingEvent, Stamp, append_events, epic_has_active_work,
    epic_scope, live_actor, missing_after_write, require_revision, task_has_active_work,
    task_scope,
};
use crate::error::DomainError;
use crate::model::{
    Capability, Epic, EpicId, Goal, GoalId, Project, ProjectId, REASON_MAX_CHARS, Revision, Task,
    TaskId, require_capability, validate_required_text,
};
use crate::queries::hierarchy::{
    find_epic, find_goal, find_project, find_task, goal_row, project_archived, project_row,
};
use crate::storage::Store;
use crate::storage::rows::format_ts;
use sqlx::{AssertSqlSafe, SqliteConnection};

// Archive is visibility only (plan/03): owner-only, one-way in v1, requires
// terminal work, never touches dependency rows and never changes counts.

async fn set_archived(
    conn: &mut SqliteConnection,
    table: &'static str,
    id: &str,
    revision: Revision,
    stamp: &Stamp,
    reason: &str,
) -> Result<(), DomainError> {
    let query = AssertSqlSafe(format!(
        "UPDATE {table} SET revision = ?1, updated_at = ?2, archived = 1, \
         archive_actor_id = ?3, archive_reason = ?4, archive_created_at = ?2 WHERE id = ?5"
    ));
    sqlx::query(query)
        .bind(revision.value())
        .bind(format_ts(&stamp.now))
        .bind(stamp.actor_id.to_string())
        .bind(reason)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

// Goal/project archive requires only terminal contained work; empty is allowed
// (plan/03). Tasks are checked besides epics so fixture-seeded inconsistencies
// cannot slip a live task under an archived scope.
async fn scope_has_nonterminal_work(
    conn: &mut SqliteConnection,
    scope_column: &'static str,
    scope: &str,
) -> Result<bool, DomainError> {
    let epics = AssertSqlSafe(format!(
        "SELECT 1 FROM epics WHERE {scope_column} = ?1 \
         AND status NOT IN ('done', 'cancelled') LIMIT 1"
    ));
    if sqlx::query(epics)
        .bind(scope)
        .fetch_optional(&mut *conn)
        .await?
        .is_some()
    {
        return Ok(true);
    }
    let tasks = AssertSqlSafe(format!(
        "SELECT 1 FROM tasks WHERE epic_id IN (SELECT id FROM epics WHERE {scope_column} = ?1) \
         AND status NOT IN ('done', 'cancelled') LIMIT 1"
    ));
    Ok(sqlx::query(tasks)
        .bind(scope)
        .fetch_optional(&mut *conn)
        .await?
        .is_some())
}

// Same quiet-work rule the epic/task archives enforce: an unexpired active
// claim or pending submission anywhere in scope must be settled first, or the
// one-way archive would freeze it forever.
async fn scope_has_active_work(
    conn: &mut SqliteConnection,
    scope_column: &'static str,
    scope: &str,
    now: &str,
) -> Result<bool, DomainError> {
    let query = AssertSqlSafe(format!(
        "SELECT 1 FROM tasks t \
         WHERE t.epic_id IN (SELECT id FROM epics WHERE {scope_column} = ?1) AND {} LIMIT 1",
        super::active_work_predicate("?2")
    ));
    Ok(sqlx::query(query)
        .bind(scope)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await?
        .is_some())
}

impl Store {
    pub async fn archive_project(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        reason: String,
    ) -> Result<CommandResult<Project>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let current = project_row(tx, &project)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                require_capability(&actor, Capability::AdministerProject)?;
                require_revision(closure_ctx.expected_revision, current.revision)?;
                if current.archived {
                    return Err(DomainError::ArchivedScope);
                }
                if scope_has_nonterminal_work(tx, "project_id", &project.to_string()).await? {
                    return Err(DomainError::InvalidState(
                        "project contains nonterminal work".into(),
                    ));
                }
                if scope_has_active_work(tx, "project_id", &project.to_string(), &format_ts(&now))
                    .await?
                {
                    return Err(DomainError::ActiveWork(
                        "a task in the project has an active claim or pending submission".into(),
                    ));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let next = current.revision.next()?;
                set_archived(tx, "projects", &project.to_string(), next, &stamp, &reason).await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "archiveProject",
                    &reason,
                    vec![PendingEvent::project(project, next)],
                )
                .await?;
                let updated = find_project(tx, &project)
                    .await?
                    .ok_or_else(|| missing_after_write("project"))?;
                Ok(CommandResult {
                    value: updated,
                    events,
                })
            })
        })
        .await
    }

    pub async fn archive_goal(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        goal: GoalId,
        reason: String,
    ) -> Result<CommandResult<Goal>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let current = goal_row(tx, &project, &goal)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                require_capability(&actor, Capability::AdministerProject)?;
                require_revision(closure_ctx.expected_revision, current.revision)?;
                if current.archived || project_archived(tx, &project).await? {
                    return Err(DomainError::ArchivedScope);
                }
                if scope_has_nonterminal_work(tx, "goal_id", &goal.to_string()).await? {
                    return Err(DomainError::InvalidState(
                        "goal contains nonterminal work".into(),
                    ));
                }
                if scope_has_active_work(tx, "goal_id", &goal.to_string(), &format_ts(&now)).await?
                {
                    return Err(DomainError::ActiveWork(
                        "a task in the goal has an active claim or pending submission".into(),
                    ));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let next = current.revision.next()?;
                set_archived(tx, "goals", &goal.to_string(), next, &stamp, &reason).await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "archiveGoal",
                    &reason,
                    vec![PendingEvent::goal(goal, next)],
                )
                .await?;
                let updated = find_goal(tx, &project, &goal)
                    .await?
                    .ok_or_else(|| missing_after_write("goal"))?;
                Ok(CommandResult {
                    value: updated,
                    events,
                })
            })
        })
        .await
    }

    pub async fn archive_epic(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        epic: EpicId,
        reason: String,
    ) -> Result<CommandResult<Epic>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let scope = epic_scope(tx, &project, &epic).await?;
                require_capability(&actor, Capability::AdministerProject)?;
                require_revision(closure_ctx.expected_revision, scope.epic.revision)?;
                scope.ensure_unarchived()?;
                if !scope.epic.status.is_terminal() {
                    return Err(DomainError::InvalidState(
                        "epic must be terminal before archive".into(),
                    ));
                }
                // Belt and braces against fixture-seeded inconsistency, like the
                // goal/project descendant checks: a live task must never be
                // frozen under a one-way archive.
                let live_task = sqlx::query(
                    "SELECT 1 FROM tasks WHERE epic_id = ?1 \
                     AND status NOT IN ('done', 'cancelled') LIMIT 1",
                )
                .bind(epic.to_string())
                .fetch_optional(&mut **tx)
                .await?;
                if live_task.is_some() {
                    return Err(DomainError::InvalidState(
                        "epic contains nonterminal work".into(),
                    ));
                }
                if epic_has_active_work(tx, epic, &format_ts(&now)).await? {
                    return Err(DomainError::ActiveWork(
                        "a descendant task has an active claim or pending submission".into(),
                    ));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let next = scope.epic.revision.next()?;
                set_archived(tx, "epics", &epic.to_string(), next, &stamp, &reason).await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "archiveEpic",
                    &reason,
                    vec![PendingEvent::epic(epic, next, scope.epic.goal_id)],
                )
                .await?;
                let updated = find_epic(tx, &project, &epic)
                    .await?
                    .ok_or_else(|| missing_after_write("epic"))?;
                Ok(CommandResult {
                    value: updated,
                    events,
                })
            })
        })
        .await
    }

    pub async fn archive_task(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        task: TaskId,
        reason: String,
    ) -> Result<CommandResult<Task>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let scope = task_scope(tx, &project, &task).await?;
                require_capability(&actor, Capability::AdministerProject)?;
                require_revision(closure_ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                if !scope.task.status.is_terminal() {
                    return Err(DomainError::InvalidState(
                        "task must be terminal before archive".into(),
                    ));
                }
                if task_has_active_work(tx, task, &format_ts(&now)).await? {
                    return Err(DomainError::ActiveWork(
                        "task has an active claim or pending submission".into(),
                    ));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let next = scope.task.revision.next()?;
                set_archived(tx, "tasks", &task.to_string(), next, &stamp, &reason).await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "archiveTask",
                    &reason,
                    vec![PendingEvent::task(task, next, scope.task.epic_id)],
                )
                .await?;
                let updated = find_task(tx, &project, &task)
                    .await?
                    .ok_or_else(|| missing_after_write("task"))?;
                Ok(CommandResult {
                    value: updated,
                    events,
                })
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests;
