use std::collections::HashMap;

use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, QueryBuilder, Row, Sqlite, SqliteConnection};
use uuid::Uuid;

use super::{
    BY_CREATED, ListParams, Page, decode_after, effective_limit, encode_cursor, projects_filter,
    push_page_clauses, scoped_filter, split_page,
};
use crate::error::DomainError;
use crate::model::{
    ActorId, Counts, Epic, EpicId, EpicStatus, Goal, GoalId, LifecycleRecord, Project, ProjectId,
    ReviewPolicy, Revision, Task, TaskId, TaskPhase, TaskStatus, TaskType, TaskTypeId,
    goal_completed,
};
use crate::storage::rows::{format_ts, parse_flag, parse_ts, parse_uuid};
use crate::storage::{StorageError, Store};

const PROJECT_COLUMNS: &str = "id, revision, created_at, updated_at, name, description, \
     settings, archived, archive_actor_id, archive_reason, archive_created_at";
const GOAL_COLUMNS: &str = "id, revision, created_at, updated_at, project_id, title, \
     description, archived, archive_actor_id, archive_reason, archive_created_at";
const TASK_TYPE_COLUMNS: &str = "id, revision, created_at, updated_at, project_id, key, label, \
     archived, builtin, requires_pull_request, runs_last";

pub(crate) const EPIC_COLUMNS: &str = "id, revision, created_at, updated_at, project_id, goal_id, \
     title, description, status, archived, \
     block_actor_id, block_reason, block_created_at, \
     archive_actor_id, archive_reason, archive_created_at, \
     cancellation_actor_id, cancellation_reason, cancellation_created_at";

pub(crate) const TASK_COLUMNS: &str = "id, revision, created_at, updated_at, project_id, epic_id, \
     title, description, type_key, status, phase, planning_required, plan_review, work_review, \
     archived, attempt_count, \
     block_actor_id, block_reason, block_created_at, \
     waiver_actor_id, waiver_reason, waiver_created_at, \
     archive_actor_id, archive_reason, archive_created_at, \
     cancellation_actor_id, cancellation_reason, cancellation_created_at";

// Counts are placeholders here; attach_*_counts fills them from the batched GROUP BY.
pub(crate) fn project_from_row(row: &SqliteRow) -> Result<Project, DomainError> {
    let id: String = row.try_get("id")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    let settings: String = row.try_get("settings")?;
    Ok(Project {
        id: ProjectId::from_uuid(parse_uuid("projects.id", &id)?),
        revision: Revision::from_stored("projects.revision", row.try_get("revision")?)?,
        created_at: parse_ts("projects.created_at", &created_at)?,
        updated_at: parse_ts("projects.updated_at", &updated_at)?,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        settings: serde_json::from_str(&settings)
            .map_err(|err| StorageError::Corrupt(format!("projects.settings: {err}")))?,
        archived: parse_flag("projects.archived", row.try_get("archived")?)?,
        epic_counts: Counts::ZERO,
        archive: lifecycle_record("projects", "archive", row)?,
    })
}

pub(crate) fn goal_from_row(row: &SqliteRow) -> Result<Goal, DomainError> {
    let id: String = row.try_get("id")?;
    let project_id: String = row.try_get("project_id")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    Ok(Goal {
        id: GoalId::from_uuid(parse_uuid("goals.id", &id)?),
        revision: Revision::from_stored("goals.revision", row.try_get("revision")?)?,
        created_at: parse_ts("goals.created_at", &created_at)?,
        updated_at: parse_ts("goals.updated_at", &updated_at)?,
        project_id: ProjectId::from_uuid(parse_uuid("goals.project_id", &project_id)?),
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        archived: parse_flag("goals.archived", row.try_get("archived")?)?,
        epic_counts: Counts::ZERO,
        completed: false,
        archive: lifecycle_record("goals", "archive", row)?,
    })
}

pub(crate) fn task_type_from_row(row: &SqliteRow) -> Result<TaskType, DomainError> {
    let id: String = row.try_get("id")?;
    let project_id: String = row.try_get("project_id")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    Ok(TaskType {
        id: TaskTypeId::from_uuid(parse_uuid("task_types.id", &id)?),
        revision: Revision::from_stored("task_types.revision", row.try_get("revision")?)?,
        created_at: parse_ts("task_types.created_at", &created_at)?,
        updated_at: parse_ts("task_types.updated_at", &updated_at)?,
        project_id: ProjectId::from_uuid(parse_uuid("task_types.project_id", &project_id)?),
        key: row.try_get("key")?,
        label: row.try_get("label")?,
        archived: parse_flag("task_types.archived", row.try_get("archived")?)?,
        builtin: parse_flag("task_types.builtin", row.try_get("builtin")?)?,
        requires_pull_request: parse_flag(
            "task_types.requires_pull_request",
            row.try_get("requires_pull_request")?,
        )?,
        runs_last: parse_flag("task_types.runs_last", row.try_get("runs_last")?)?,
    })
}

pub(crate) async fn task_type_requires_pull_request(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    key: &str,
) -> Result<bool, DomainError> {
    let stored: i64 = sqlx::query_scalar(
        "SELECT requires_pull_request FROM task_types WHERE project_id = ?1 AND key = ?2",
    )
    .bind(project.to_string())
    .bind(key)
    .fetch_one(&mut *conn)
    .await?;
    Ok(parse_flag("task_types.requires_pull_request", stored)?)
}

fn lifecycle_record(
    table: &str,
    prefix: &str,
    row: &SqliteRow,
) -> Result<Option<LifecycleRecord>, DomainError> {
    let actor_col = format!("{prefix}_actor_id");
    let reason_col = format!("{prefix}_reason");
    let created_col = format!("{prefix}_created_at");
    let actor_id: Option<String> = row.try_get(actor_col.as_str())?;
    let Some(actor_id) = actor_id else {
        return Ok(None);
    };
    let reason: Option<String> = row.try_get(reason_col.as_str())?;
    let created_at: Option<String> = row.try_get(created_col.as_str())?;
    let (Some(reason), Some(created_at)) = (reason, created_at) else {
        return Err(StorageError::Corrupt(format!("{table}: partial {prefix} record")).into());
    };
    Ok(Some(LifecycleRecord {
        actor_id: ActorId::from_uuid(parse_uuid(&actor_col, &actor_id)?),
        reason,
        created_at: parse_ts(&created_col, &created_at)?,
    }))
}

pub(crate) fn epic_from_row(row: &SqliteRow) -> Result<Epic, DomainError> {
    let id: String = row.try_get("id")?;
    let project_id: String = row.try_get("project_id")?;
    let goal_id: String = row.try_get("goal_id")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    let status: String = row.try_get("status")?;
    Ok(Epic {
        id: EpicId::from_uuid(parse_uuid("epics.id", &id)?),
        revision: Revision::from_stored("epics.revision", row.try_get("revision")?)?,
        created_at: parse_ts("epics.created_at", &created_at)?,
        updated_at: parse_ts("epics.updated_at", &updated_at)?,
        project_id: ProjectId::from_uuid(parse_uuid("epics.project_id", &project_id)?),
        goal_id: GoalId::from_uuid(parse_uuid("epics.goal_id", &goal_id)?),
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        status: EpicStatus::parse(&status)
            .ok_or_else(|| StorageError::Corrupt(format!("epics.status: {status:?}")))?,
        archived: parse_flag("epics.archived", row.try_get("archived")?)?,
        task_counts: Counts::ZERO,
        block: lifecycle_record("epics", "block", row)?,
        archive: lifecycle_record("epics", "archive", row)?,
        cancellation: lifecycle_record("epics", "cancellation", row)?,
    })
}

pub(crate) fn parse_review_policy(column: &str, value: &str) -> Result<ReviewPolicy, DomainError> {
    match value {
        "human" => Ok(ReviewPolicy::Human),
        "agent" => Ok(ReviewPolicy::Agent),
        "none" => Ok(ReviewPolicy::None),
        other => Err(StorageError::Corrupt(format!("{column}: {other:?}")).into()),
    }
}

pub(crate) fn task_from_row(row: &SqliteRow) -> Result<Task, DomainError> {
    let id: String = row.try_get("id")?;
    let project_id: String = row.try_get("project_id")?;
    let epic_id: String = row.try_get("epic_id")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    let status: String = row.try_get("status")?;
    let phase: String = row.try_get("phase")?;
    let plan_review: String = row.try_get("plan_review")?;
    let work_review: String = row.try_get("work_review")?;
    Ok(Task {
        id: TaskId::from_uuid(parse_uuid("tasks.id", &id)?),
        revision: Revision::from_stored("tasks.revision", row.try_get("revision")?)?,
        created_at: parse_ts("tasks.created_at", &created_at)?,
        updated_at: parse_ts("tasks.updated_at", &updated_at)?,
        project_id: ProjectId::from_uuid(parse_uuid("tasks.project_id", &project_id)?),
        epic_id: EpicId::from_uuid(parse_uuid("tasks.epic_id", &epic_id)?),
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        type_key: row.try_get("type_key")?,
        status: TaskStatus::parse(&status)
            .ok_or_else(|| StorageError::Corrupt(format!("tasks.status: {status:?}")))?,
        phase: TaskPhase::parse(&phase)
            .ok_or_else(|| StorageError::Corrupt(format!("tasks.phase: {phase:?}")))?,
        planning_required: parse_flag(
            "tasks.planning_required",
            row.try_get("planning_required")?,
        )?,
        plan_review: parse_review_policy("tasks.plan_review", &plan_review)?,
        work_review: parse_review_policy("tasks.work_review", &work_review)?,
        archived: parse_flag("tasks.archived", row.try_get("archived")?)?,
        attempt_count: row.try_get("attempt_count")?,
        block: lifecycle_record("tasks", "block", row)?,
        waiver: lifecycle_record("tasks", "waiver", row)?,
        archive: lifecycle_record("tasks", "archive", row)?,
        cancellation: lifecycle_record("tasks", "cancellation", row)?,
    })
}

// Column parameter for batched count queries. Using an enum instead of &str
// prevents any future caller from passing user-controlled column names.
pub(crate) enum CountScope {
    Project,
    Goal,
    Epic,
}

impl CountScope {
    fn column(&self) -> &'static str {
        match self {
            CountScope::Project => "project_id",
            CountScope::Goal => "goal_id",
            CountScope::Epic => "epic_id",
        }
    }
}

// One batched GROUP BY per page (plan/05); never per-node queries.
async fn epic_counts_by(
    conn: &mut SqliteConnection,
    scope: CountScope,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Counts>, DomainError> {
    let column = scope.column();
    let mut map: HashMap<Uuid, Counts> = ids.iter().map(|id| (*id, Counts::ZERO)).collect();
    if map.is_empty() {
        return Ok(map);
    }
    let mut builder = QueryBuilder::<Sqlite>::new("SELECT ");
    builder
        .push(column)
        .push(" AS scope, status, COUNT(*) AS n FROM epics WHERE ")
        .push(column)
        .push(" IN (");
    let mut separated = builder.separated(", ");
    for id in ids {
        separated.push_bind(id.to_string());
    }
    builder.push(") GROUP BY scope, status");
    let rows = builder.build().fetch_all(&mut *conn).await?;
    for row in rows {
        let scope: String = row.try_get("scope")?;
        let status: String = row.try_get("status")?;
        let n: i64 = row.try_get("n")?;
        let scope = parse_uuid("epics.scope", &scope)?;
        let counts = map
            .get_mut(&scope)
            .ok_or_else(|| StorageError::Corrupt(format!("epics.{column}: {scope}")))?;
        counts.total += n;
        match status.as_str() {
            "done" => counts.done += n,
            "cancelled" => counts.cancelled += n,
            "proposed" | "open" | "active" => {}
            other => {
                return Err(StorageError::Corrupt(format!("epics.status: {other:?}")).into());
            }
        }
        // waived stays 0: epics carry no waivers in v1; waivers are task-level.
    }
    Ok(map)
}

async fn attach_project_counts(
    conn: &mut SqliteConnection,
    projects: &mut [Project],
) -> Result<(), DomainError> {
    let ids: Vec<Uuid> = projects
        .iter()
        .map(|project| project.id.as_uuid())
        .collect();
    let counts = epic_counts_by(conn, CountScope::Project, &ids).await?;
    for project in projects {
        project.epic_counts = counts
            .get(&project.id.as_uuid())
            .copied()
            .unwrap_or(Counts::ZERO);
    }
    Ok(())
}

pub(crate) async fn attach_goal_counts(
    conn: &mut SqliteConnection,
    goals: &mut [Goal],
) -> Result<(), DomainError> {
    let ids: Vec<Uuid> = goals.iter().map(|goal| goal.id.as_uuid()).collect();
    let counts = epic_counts_by(conn, CountScope::Goal, &ids).await?;
    for goal in goals {
        goal.epic_counts = counts
            .get(&goal.id.as_uuid())
            .copied()
            .unwrap_or(Counts::ZERO);
        goal.completed = goal_completed(&goal.epic_counts);
    }
    Ok(())
}

// Single-query task counts with conditional aggregation for waivers.
pub(crate) async fn task_counts_by(
    conn: &mut SqliteConnection,
    scope: CountScope,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Counts>, DomainError> {
    let column = scope.column();
    let mut map: HashMap<Uuid, Counts> = ids.iter().map(|id| (*id, Counts::ZERO)).collect();
    if map.is_empty() {
        return Ok(map);
    }
    let mut builder = QueryBuilder::<Sqlite>::new("SELECT ");
    builder
        .push(column)
        .push(
            " AS scope, status, COUNT(*) AS n, \
             SUM(CASE WHEN waiver_actor_id IS NOT NULL THEN 1 ELSE 0 END) AS waived \
             FROM tasks WHERE ",
        )
        .push(column)
        .push(" IN (");
    let mut separated = builder.separated(", ");
    for id in ids {
        separated.push_bind(id.to_string());
    }
    builder.push(") GROUP BY scope, status");
    let rows = builder.build().fetch_all(&mut *conn).await?;
    for row in rows {
        let scope_val: String = row.try_get("scope")?;
        let status: String = row.try_get("status")?;
        let n: i64 = row.try_get("n")?;
        let waived: i64 = row.try_get("waived")?;
        let scope_val = parse_uuid("tasks.scope", &scope_val)?;
        let counts = map
            .get_mut(&scope_val)
            .ok_or_else(|| StorageError::Corrupt(format!("tasks.{column}: {scope_val}")))?;
        counts.total += n;
        match status.as_str() {
            "done" => counts.done += n,
            "cancelled" => {
                counts.cancelled += n;
                counts.waived += waived;
            }
            "proposed" | "open" | "active" => {}
            other => {
                return Err(StorageError::Corrupt(format!("tasks.status: {other:?}")).into());
            }
        }
    }
    Ok(map)
}

async fn attach_epic_task_counts(
    conn: &mut SqliteConnection,
    epics: &mut [Epic],
) -> Result<(), DomainError> {
    let ids: Vec<Uuid> = epics.iter().map(|epic| epic.id.as_uuid()).collect();
    let counts = task_counts_by(conn, CountScope::Epic, &ids).await?;
    for epic in epics {
        epic.task_counts = counts
            .get(&epic.id.as_uuid())
            .copied()
            .unwrap_or(Counts::ZERO);
    }
    Ok(())
}

pub(crate) async fn project_exists(
    conn: &mut SqliteConnection,
    id: &ProjectId,
) -> Result<bool, DomainError> {
    Ok(sqlx::query("SELECT 1 FROM projects WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .is_some())
}

// Shared archived-scope guard: NotFound when missing, true when the project scope is frozen.
pub(crate) async fn project_archived(
    conn: &mut SqliteConnection,
    id: &ProjectId,
) -> Result<bool, DomainError> {
    let archived: Option<i64> = sqlx::query_scalar("SELECT archived FROM projects WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&mut *conn)
        .await?;
    match archived {
        Some(value) => Ok(parse_flag("projects.archived", value)?),
        None => Err(DomainError::NotFound),
    }
}

// Row-only selectors for mutation guard loads: no epic-counts GROUP BY on the write path.
pub(crate) async fn project_row(
    conn: &mut SqliteConnection,
    id: &ProjectId,
) -> Result<Option<Project>, DomainError> {
    // AssertSqlSafe: interpolates a compile-time column list only.
    let query = AssertSqlSafe(format!(
        "SELECT {PROJECT_COLUMNS} FROM projects WHERE id = ?1"
    ));
    sqlx::query(query)
        .bind(id.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .map(|row| project_from_row(&row))
        .transpose()
}

pub(crate) async fn find_project(
    conn: &mut SqliteConnection,
    id: &ProjectId,
) -> Result<Option<Project>, DomainError> {
    let Some(mut project) = project_row(conn, id).await? else {
        return Ok(None);
    };
    attach_project_counts(conn, std::slice::from_mut(&mut project)).await?;
    Ok(Some(project))
}

// Row-only, scoped by project so a cross-project id never leaks another project's goal.
pub(crate) async fn goal_row(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    goal: &GoalId,
) -> Result<Option<Goal>, DomainError> {
    let query = AssertSqlSafe(format!(
        "SELECT {GOAL_COLUMNS} FROM goals WHERE id = ?1 AND project_id = ?2"
    ));
    sqlx::query(query)
        .bind(goal.to_string())
        .bind(project.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .map(|row| goal_from_row(&row))
        .transpose()
}

pub(crate) async fn find_goal(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    goal: &GoalId,
) -> Result<Option<Goal>, DomainError> {
    let Some(mut goal) = goal_row(conn, project, goal).await? else {
        return Ok(None);
    };
    attach_goal_counts(conn, std::slice::from_mut(&mut goal)).await?;
    Ok(Some(goal))
}

pub(crate) async fn find_task_type(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    task_type: &TaskTypeId,
) -> Result<Option<TaskType>, DomainError> {
    let query = AssertSqlSafe(format!(
        "SELECT {TASK_TYPE_COLUMNS} FROM task_types WHERE id = ?1 AND project_id = ?2"
    ));
    sqlx::query(query)
        .bind(task_type.to_string())
        .bind(project.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .map(|row| task_type_from_row(&row))
        .transpose()
}

pub(crate) async fn epic_row(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    epic: &EpicId,
) -> Result<Option<Epic>, DomainError> {
    let query = AssertSqlSafe(format!(
        "SELECT {EPIC_COLUMNS} FROM epics WHERE id = ?1 AND project_id = ?2"
    ));
    sqlx::query(query)
        .bind(epic.to_string())
        .bind(project.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .map(|row| epic_from_row(&row))
        .transpose()
}

pub(crate) async fn find_epic(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    epic: &EpicId,
) -> Result<Option<Epic>, DomainError> {
    let Some(mut epic) = epic_row(conn, project, epic).await? else {
        return Ok(None);
    };
    attach_epic_task_counts(conn, std::slice::from_mut(&mut epic)).await?;
    Ok(Some(epic))
}

pub(crate) async fn task_row(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    task: &TaskId,
) -> Result<Option<Task>, DomainError> {
    let query = AssertSqlSafe(format!(
        "SELECT {TASK_COLUMNS} FROM tasks WHERE id = ?1 AND project_id = ?2"
    ));
    sqlx::query(query)
        .bind(task.to_string())
        .bind(project.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .map(|row| task_from_row(&row))
        .transpose()
}

// Tasks are leaves: no child counts to attach (unlike find_project/find_goal/find_epic).
pub(crate) async fn find_task(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    task: &TaskId,
) -> Result<Option<Task>, DomainError> {
    task_row(conn, project, task).await
}

pub(crate) async fn goal_exists(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    goal: &GoalId,
) -> Result<bool, DomainError> {
    Ok(
        sqlx::query("SELECT 1 FROM goals WHERE id = ?1 AND project_id = ?2")
            .bind(goal.to_string())
            .bind(project.to_string())
            .fetch_optional(&mut *conn)
            .await?
            .is_some(),
    )
}

pub(crate) async fn epic_exists(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    epic: &EpicId,
) -> Result<bool, DomainError> {
    Ok(
        sqlx::query("SELECT 1 FROM epics WHERE id = ?1 AND project_id = ?2")
            .bind(epic.to_string())
            .bind(project.to_string())
            .fetch_optional(&mut *conn)
            .await?
            .is_some(),
    )
}

pub(crate) async fn task_exists(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    task: &TaskId,
) -> Result<bool, DomainError> {
    Ok(
        sqlx::query("SELECT 1 FROM tasks WHERE id = ?1 AND project_id = ?2")
            .bind(task.to_string())
            .bind(project.to_string())
            .fetch_optional(&mut *conn)
            .await?
            .is_some(),
    )
}

pub(crate) async fn list_projects(
    conn: &mut SqliteConnection,
    params: &ListParams,
) -> Result<Page<Project>, DomainError> {
    let limit = effective_limit(params)?;
    let filter = projects_filter(params.include_archived);
    let after = decode_after(params, "listProjects", &filter)?;
    let mut builder =
        QueryBuilder::<Sqlite>::new(format!("SELECT {PROJECT_COLUMNS} FROM projects"));
    push_page_clauses(&mut builder, None, params.include_archived, &after, limit);
    let rows = builder.build().fetch_all(&mut *conn).await?;
    let items = rows
        .iter()
        .map(project_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let mut page = split_page(items, limit, |project: &Project| {
        encode_cursor(
            "listProjects",
            &filter,
            &format_ts(&project.created_at),
            &project.id.to_string(),
        )
    });
    attach_project_counts(conn, &mut page.items).await?;
    Ok(page)
}

pub(crate) async fn list_goals(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    params: &ListParams,
) -> Result<Page<Goal>, DomainError> {
    let limit = effective_limit(params)?;
    // Route membership before cursor validity (plan/04): unknown project is 404.
    if !project_exists(conn, project).await? {
        return Err(DomainError::NotFound);
    }
    let filter = scoped_filter(project, params.include_archived);
    let after = decode_after(params, "listGoals", &filter)?;
    let mut builder = QueryBuilder::<Sqlite>::new(format!("SELECT {GOAL_COLUMNS} FROM goals"));
    push_page_clauses(
        &mut builder,
        Some(project),
        params.include_archived,
        &after,
        limit,
    );
    let rows = builder.build().fetch_all(&mut *conn).await?;
    let items = rows
        .iter()
        .map(goal_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let mut page = split_page(items, limit, |goal: &Goal| {
        encode_cursor(
            "listGoals",
            &filter,
            &format_ts(&goal.created_at),
            &goal.id.to_string(),
        )
    });
    attach_goal_counts(conn, &mut page.items).await?;
    Ok(page)
}

pub(crate) async fn list_task_types(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    params: &ListParams,
) -> Result<Page<TaskType>, DomainError> {
    let limit = effective_limit(params)?;
    if !project_exists(conn, project).await? {
        return Err(DomainError::NotFound);
    }
    let filter = scoped_filter(project, params.include_archived);
    let after = decode_after(params, "listTaskTypes", &filter)?;
    let mut builder =
        QueryBuilder::<Sqlite>::new(format!("SELECT {TASK_TYPE_COLUMNS} FROM task_types"));
    push_page_clauses(
        &mut builder,
        Some(project),
        params.include_archived,
        &after,
        limit,
    );
    let rows = builder.build().fetch_all(&mut *conn).await?;
    let items = rows
        .iter()
        .map(task_type_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(split_page(items, limit, |task_type: &TaskType| {
        encode_cursor(
            "listTaskTypes",
            &filter,
            &format_ts(&task_type.created_at),
            &task_type.id.to_string(),
        )
    }))
}

// Optional filters per the listEpics contract (plan/07); each narrows the SQL WHERE clause
// and is hashed into the cursor fingerprint so cursors cannot cross filter sets.
#[derive(Debug, Clone, Default)]
pub struct EpicListFilters {
    pub goal_id: Option<GoalId>,
    pub status: Option<EpicStatus>,
}

// Optional filters per the listTasks contract (plan/07); same fingerprinting as epics.
#[derive(Debug, Clone, Default)]
pub struct TaskListFilters {
    pub epic_id: Option<EpicId>,
    pub status: Option<TaskStatus>,
    pub phase: Option<TaskPhase>,
    pub type_key: Option<String>,
}

// Absent filters render "none"; present values are prefixed so a value literally
// named "none" (a legal type key) cannot collide with the absent token.
pub(crate) fn filter_token(value: Option<impl std::fmt::Display>) -> String {
    value.map_or_else(|| "none".to_string(), |v| format!("some:{v}"))
}

fn epics_filter(project: &ProjectId, filters: &EpicListFilters, include_archived: bool) -> String {
    format!(
        "project={project}&goal={}&status={}&include_archived={include_archived}",
        filter_token(filters.goal_id.as_ref()),
        filter_token(filters.status.map(EpicStatus::as_str)),
    )
}

fn tasks_filter(project: &ProjectId, filters: &TaskListFilters, include_archived: bool) -> String {
    format!(
        "project={project}&epic={}&status={}&phase={}&type_key={}&include_archived={include_archived}",
        filter_token(filters.epic_id.as_ref()),
        filter_token(filters.status.map(TaskStatus::as_str)),
        filter_token(filters.phase.map(TaskPhase::as_str)),
        filter_token(filters.type_key.as_deref()),
    )
}

pub(crate) async fn list_epics(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    filters: &EpicListFilters,
    params: &ListParams,
) -> Result<Page<Epic>, DomainError> {
    let limit = effective_limit(params)?;
    // Route membership before cursor validity (plan/04): unknown project or goal is 404.
    if !project_exists(conn, project).await? {
        return Err(DomainError::NotFound);
    }
    if let Some(goal) = filters.goal_id
        && !goal_exists(conn, project, &goal).await?
    {
        return Err(DomainError::NotFound);
    }
    let filter = epics_filter(project, filters, params.include_archived);
    let after = decode_after(params, "listEpics", &filter)?;
    let mut builder = QueryBuilder::<Sqlite>::new(format!("SELECT {EPIC_COLUMNS} FROM epics"));
    builder
        .push(" WHERE project_id = ")
        .push_bind(project.to_string());
    if let Some(goal) = filters.goal_id {
        builder.push(" AND goal_id = ").push_bind(goal.to_string());
    }
    if let Some(status) = filters.status {
        builder.push(" AND status = ").push_bind(status.as_str());
    }
    if !params.include_archived {
        builder.push(" AND archived = 0");
    }
    BY_CREATED.push_page(&mut builder, " AND ", &after, limit);
    let rows = builder.build().fetch_all(&mut *conn).await?;
    let items = rows
        .iter()
        .map(epic_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let mut page = split_page(items, limit, |epic: &Epic| {
        encode_cursor(
            "listEpics",
            &filter,
            &format_ts(&epic.created_at),
            &epic.id.to_string(),
        )
    });
    attach_epic_task_counts(conn, &mut page.items).await?;
    Ok(page)
}

pub(crate) async fn list_tasks(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    filters: &TaskListFilters,
    params: &ListParams,
) -> Result<Page<Task>, DomainError> {
    let limit = effective_limit(params)?;
    // Route membership before cursor validity (plan/04): unknown project or epic is 404.
    if !project_exists(conn, project).await? {
        return Err(DomainError::NotFound);
    }
    if let Some(epic) = filters.epic_id
        && !epic_exists(conn, project, &epic).await?
    {
        return Err(DomainError::NotFound);
    }
    let filter = tasks_filter(project, filters, params.include_archived);
    let after = decode_after(params, "listTasks", &filter)?;
    let mut builder = QueryBuilder::<Sqlite>::new(format!("SELECT {TASK_COLUMNS} FROM tasks"));
    builder
        .push(" WHERE project_id = ")
        .push_bind(project.to_string());
    if let Some(epic) = filters.epic_id {
        builder.push(" AND epic_id = ").push_bind(epic.to_string());
    }
    if let Some(status) = filters.status {
        builder.push(" AND status = ").push_bind(status.as_str());
    }
    if let Some(phase) = filters.phase {
        builder.push(" AND phase = ").push_bind(phase.as_str());
    }
    if let Some(type_key) = &filters.type_key {
        builder.push(" AND type_key = ").push_bind(type_key.clone());
    }
    if !params.include_archived {
        builder.push(" AND archived = 0");
    }
    BY_CREATED.push_page(&mut builder, " AND ", &after, limit);
    let rows = builder.build().fetch_all(&mut *conn).await?;
    let items = rows
        .iter()
        .map(task_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(split_page(items, limit, |task: &Task| {
        encode_cursor(
            "listTasks",
            &filter,
            &format_ts(&task.created_at),
            &task.id.to_string(),
        )
    }))
}

// Public read surface; downstream never touches the pool directly. Each read runs
// in a deferred read transaction so the entity row and its counts share one snapshot.
// Authentication is enforced by the server layer (step 015), not here; these methods
// accept resource IDs only and assume the caller is authorized.
impl Store {
    pub async fn get_project(&self, id: &ProjectId) -> Result<Project, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let found = find_project(&mut tx, id).await?;
        tx.commit().await.map_err(StorageError::from)?;
        found.ok_or(DomainError::NotFound)
    }

    pub async fn get_goal(&self, project: &ProjectId, goal: &GoalId) -> Result<Goal, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let found = find_goal(&mut tx, project, goal).await?;
        tx.commit().await.map_err(StorageError::from)?;
        found.ok_or(DomainError::NotFound)
    }

    pub async fn list_projects(&self, params: &ListParams) -> Result<Page<Project>, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let page = list_projects(&mut tx, params).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(page)
    }

    pub async fn list_goals(
        &self,
        project: &ProjectId,
        params: &ListParams,
    ) -> Result<Page<Goal>, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let page = list_goals(&mut tx, project, params).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(page)
    }

    pub async fn list_task_types(
        &self,
        project: &ProjectId,
        params: &ListParams,
    ) -> Result<Page<TaskType>, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let page = list_task_types(&mut tx, project, params).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(page)
    }

    pub async fn get_epic(&self, project: &ProjectId, epic: &EpicId) -> Result<Epic, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let found = find_epic(&mut tx, project, epic).await?;
        tx.commit().await.map_err(StorageError::from)?;
        found.ok_or(DomainError::NotFound)
    }

    pub async fn get_task(&self, project: &ProjectId, task: &TaskId) -> Result<Task, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let found = find_task(&mut tx, project, task).await?;
        tx.commit().await.map_err(StorageError::from)?;
        found.ok_or(DomainError::NotFound)
    }

    pub async fn list_epics(
        &self,
        project: &ProjectId,
        filters: &EpicListFilters,
        params: &ListParams,
    ) -> Result<Page<Epic>, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let page = list_epics(&mut tx, project, filters, params).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(page)
    }

    pub async fn list_tasks(
        &self,
        project: &ProjectId,
        filters: &TaskListFilters,
        params: &ListParams,
    ) -> Result<Page<Task>, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        let page = list_tasks(&mut tx, project, filters, params).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(page)
    }
}

#[cfg(test)]
mod integration_tests;
