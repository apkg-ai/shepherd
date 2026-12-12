use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, QueryBuilder, Row, Sqlite, SqliteConnection};
use uuid::Uuid;

use super::{
    BY_CREATED, ListParams, Page, decode_after, effective_limit, encode_cursor, split_page,
};
use crate::error::DomainError;
use crate::model::{
    Actor, Counts, Dependency, DependencyId, DependencyLevel, EntityStatus, EpicId, GoalId,
    ProjectId, Revision, TaskId,
};
use crate::queries::hierarchy::{
    epic_exists, epic_row, filter_token, goal_exists, goal_row, project_exists,
};
use crate::storage::rows::{format_ts, parse_ts, parse_uuid};
use crate::storage::{StorageError, Store};
use crate::workflow::eligibility::{
    evaluate_epic, evaluate_task, load_epic_snapshots, load_task_snapshots,
};

// Contract bounds (plan/05): complete scoped graph or graph_too_large, never partial.
pub const GRAPH_MAX_NODES: i64 = 2_000;
pub const GRAPH_MAX_DEPENDENCIES: i64 = 4_000;

#[derive(Debug)]
pub struct GraphNode {
    pub id: Uuid,
    pub title: String,
    pub status: EntityStatus,
    pub eligibility: crate::workflow::eligibility::Eligibility,
    pub counts: Counts,
}

#[derive(Debug)]
pub struct Graph {
    pub level: DependencyLevel,
    pub scope_id: Uuid,
    pub nodes: Vec<GraphNode>,
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone, Default)]
pub struct DependencyListFilters {
    pub level: Option<DependencyLevel>,
    pub scope_id: Option<Uuid>,
}

pub(crate) const DEPENDENCY_COLUMNS: &str =
    "id, revision, created_at, updated_at, project_id, dependent_id, prerequisite_id";

pub(crate) fn dependency_table(level: DependencyLevel) -> &'static str {
    match level {
        DependencyLevel::Epic => "epic_dependencies",
        DependencyLevel::Task => "task_dependencies",
    }
}

// Single source for the level → dependent-parent mapping: every scoped-edge
// query (graph payloads, bounds, listing, cycle check) derives from this pair
// so the scope rule cannot drift between call sites.
pub(crate) fn scope_parent(level: DependencyLevel) -> (&'static str, &'static str) {
    match level {
        DependencyLevel::Epic => ("epics", "goal_id"),
        DependencyLevel::Task => ("tasks", "epic_id"),
    }
}

pub(crate) fn scope_rule(level: DependencyLevel) -> &'static str {
    match level {
        DependencyLevel::Epic => "epic dependencies must stay inside one goal",
        DependencyLevel::Task => "task dependencies must stay inside one epic",
    }
}

// `dependent_id IN (SELECT id FROM <parent> WHERE <column> = ?N)` fragment.
pub(crate) fn scoped_dependent_clause(level: DependencyLevel, placeholder: &str) -> String {
    let (parent, column) = scope_parent(level);
    format!("dependent_id IN (SELECT id FROM {parent} WHERE {column} = {placeholder})")
}

pub(crate) fn dependency_from_row(
    level: DependencyLevel,
    row: &SqliteRow,
) -> Result<Dependency, DomainError> {
    let table = dependency_table(level);
    let id: String = row.try_get("id")?;
    let project_id: String = row.try_get("project_id")?;
    let dependent_id: String = row.try_get("dependent_id")?;
    let prerequisite_id: String = row.try_get("prerequisite_id")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    let revision: i64 = row.try_get("revision")?;
    Ok(Dependency {
        id: DependencyId::from_uuid(parse_uuid(&format!("{table}.id"), &id)?),
        revision: Revision::from_stored(&format!("{table}.revision"), revision)?,
        created_at: parse_ts(&format!("{table}.created_at"), &created_at)?,
        updated_at: parse_ts(&format!("{table}.updated_at"), &updated_at)?,
        project_id: ProjectId::from_uuid(parse_uuid(&format!("{table}.project_id"), &project_id)?),
        level,
        dependent_id: parse_uuid(&format!("{table}.dependent_id"), &dependent_id)?,
        prerequisite_id: parse_uuid(&format!("{table}.prerequisite_id"), &prerequisite_id)?,
    })
}

// One collection over two tables: probe epic first, then task.
pub(crate) async fn find_dependency(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    dependency: &DependencyId,
) -> Result<Option<Dependency>, DomainError> {
    for level in [DependencyLevel::Epic, DependencyLevel::Task] {
        let query = AssertSqlSafe(format!(
            "SELECT {DEPENDENCY_COLUMNS} FROM {} WHERE id = ?1 AND project_id = ?2",
            dependency_table(level)
        ));
        let row = sqlx::query(query)
            .bind(dependency.to_string())
            .bind(project.to_string())
            .fetch_optional(&mut *conn)
            .await?;
        if let Some(row) = row {
            return Ok(Some(dependency_from_row(level, &row)?));
        }
    }
    Ok(None)
}

// Scoped edge list for graph payloads; scope invariants keep every edge inside
// the dependent's parent, so joining the dependent side is complete.
async fn scoped_dependencies(
    conn: &mut SqliteConnection,
    level: DependencyLevel,
    scope: &Uuid,
) -> Result<Vec<Dependency>, DomainError> {
    let query = AssertSqlSafe(format!(
        "SELECT {DEPENDENCY_COLUMNS} FROM {} WHERE {} ORDER BY created_at ASC, id ASC",
        dependency_table(level),
        scoped_dependent_clause(level, "?1"),
    ));
    sqlx::query(query)
        .bind(scope.to_string())
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|row| dependency_from_row(level, row))
        .collect()
}

async fn enforce_graph_bounds(
    conn: &mut SqliteConnection,
    level: DependencyLevel,
    scope: &Uuid,
) -> Result<(), DomainError> {
    let (parent, column) = scope_parent(level);
    let node_sql = AssertSqlSafe(format!("SELECT COUNT(*) FROM {parent} WHERE {column} = ?1"));
    let edge_sql = AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM {} WHERE {}",
        dependency_table(level),
        scoped_dependent_clause(level, "?1"),
    ));
    let nodes: i64 = sqlx::query_scalar(node_sql)
        .bind(scope.to_string())
        .fetch_one(&mut *conn)
        .await?;
    let dependencies: i64 = sqlx::query_scalar(edge_sql)
        .bind(scope.to_string())
        .fetch_one(&mut *conn)
        .await?;
    if nodes > GRAPH_MAX_NODES || dependencies > GRAPH_MAX_DEPENDENCIES {
        return Err(DomainError::GraphTooLarge {
            nodes,
            dependencies,
        });
    }
    Ok(())
}

fn dependencies_filter(project: &ProjectId, filters: &DependencyListFilters) -> String {
    format!(
        "project={project}&level={}&scope={}",
        filter_token(filters.level.map(DependencyLevel::as_str)),
        filter_token(filters.scope_id.as_ref()),
    )
}

// One UNION ALL arm per table; the outer query applies the shared keyset order.
fn push_dependency_arm(
    builder: &mut QueryBuilder<Sqlite>,
    level: DependencyLevel,
    project: &ProjectId,
    scope: Option<&Uuid>,
) {
    let (parent, column) = scope_parent(level);
    builder
        .push("SELECT '")
        .push(level.as_str())
        .push("' AS level, ")
        .push(DEPENDENCY_COLUMNS)
        .push(" FROM ")
        .push(dependency_table(level))
        .push(" WHERE project_id = ")
        .push_bind(project.to_string());
    if let Some(scope) = scope {
        builder
            .push(" AND dependent_id IN (SELECT id FROM ")
            .push(parent)
            .push(" WHERE ")
            .push(column)
            .push(" = ")
            .push_bind(scope.to_string())
            .push(")");
    }
}

// Graph reads and the dependency collection. Like the hierarchy read surface,
// authentication is enforced by the server layer; the actor only shapes
// per-node eligibility.
impl Store {
    pub async fn get_goal_graph(
        &self,
        actor: &Actor,
        project: &ProjectId,
        goal: &GoalId,
    ) -> Result<Graph, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        goal_row(&mut tx, project, goal)
            .await?
            .ok_or(DomainError::NotFound)?;
        let scope = goal.as_uuid();
        enforce_graph_bounds(&mut tx, DependencyLevel::Epic, &scope).await?;

        let ids: Vec<EpicId> = sqlx::query_scalar(
            "SELECT id FROM epics WHERE goal_id = ?1 ORDER BY created_at ASC, id ASC",
        )
        .bind(goal.to_string())
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|id: &String| Ok(EpicId::from_uuid(parse_uuid("epics.id", id)?)))
        .collect::<Result<Vec<_>, DomainError>>()?;
        let now = self.clock().now();
        let mut snapshots = load_epic_snapshots(&mut tx, project, &ids, now).await?;
        let mut nodes = Vec::with_capacity(ids.len());
        for id in &ids {
            let snapshot = snapshots
                .remove(id)
                .ok_or_else(|| StorageError::Corrupt(format!("epics.id: {id}")))?;
            let eligibility = evaluate_epic(&snapshot, actor, now);
            nodes.push(GraphNode {
                id: id.as_uuid(),
                title: snapshot.epic.title,
                status: snapshot.epic.status.into(),
                eligibility,
                counts: snapshot.epic.task_counts,
            });
        }
        let dependencies = scoped_dependencies(&mut tx, DependencyLevel::Epic, &scope).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(Graph {
            level: DependencyLevel::Epic,
            scope_id: scope,
            nodes,
            dependencies,
        })
    }

    pub async fn get_epic_graph(
        &self,
        actor: &Actor,
        project: &ProjectId,
        epic: &EpicId,
    ) -> Result<Graph, DomainError> {
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        epic_row(&mut tx, project, epic)
            .await?
            .ok_or(DomainError::NotFound)?;
        let scope = epic.as_uuid();
        enforce_graph_bounds(&mut tx, DependencyLevel::Task, &scope).await?;

        let ids: Vec<TaskId> = sqlx::query_scalar(
            "SELECT id FROM tasks WHERE epic_id = ?1 ORDER BY created_at ASC, id ASC",
        )
        .bind(epic.to_string())
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|id: &String| Ok(TaskId::from_uuid(parse_uuid("tasks.id", id)?)))
        .collect::<Result<Vec<_>, DomainError>>()?;
        let now = self.clock().now();
        let mut snapshots = load_task_snapshots(&mut tx, project, &ids).await?;
        let mut nodes = Vec::with_capacity(ids.len());
        for id in &ids {
            let snapshot = snapshots
                .remove(id)
                .ok_or_else(|| StorageError::Corrupt(format!("tasks.id: {id}")))?;
            let eligibility = evaluate_task(&snapshot, actor, now);
            nodes.push(GraphNode {
                id: id.as_uuid(),
                title: snapshot.task.title,
                status: snapshot.task.status.into(),
                eligibility,
                // Tasks are leaves; the contract still requires the field.
                counts: Counts::ZERO,
            });
        }
        let dependencies = scoped_dependencies(&mut tx, DependencyLevel::Task, &scope).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(Graph {
            level: DependencyLevel::Task,
            scope_id: scope,
            nodes,
            dependencies,
        })
    }

    pub async fn list_dependencies(
        &self,
        project: &ProjectId,
        filters: &DependencyListFilters,
        params: &ListParams,
    ) -> Result<Page<Dependency>, DomainError> {
        let limit = effective_limit(params)?;
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        // Route membership before cursor validity (plan/04): unknown project or
        // scope is 404, matching the sibling list endpoints.
        if !project_exists(&mut tx, project).await? {
            return Err(DomainError::NotFound);
        }
        if let Some(scope) = filters.scope_id {
            let known = match filters.level {
                Some(DependencyLevel::Epic) => {
                    goal_exists(&mut tx, project, &GoalId::from_uuid(scope)).await?
                }
                Some(DependencyLevel::Task) => {
                    epic_exists(&mut tx, project, &EpicId::from_uuid(scope)).await?
                }
                None => {
                    goal_exists(&mut tx, project, &GoalId::from_uuid(scope)).await?
                        || epic_exists(&mut tx, project, &EpicId::from_uuid(scope)).await?
                }
            };
            if !known {
                return Err(DomainError::NotFound);
            }
        }
        let filter = dependencies_filter(project, filters);
        let after = decode_after(params, "listDependencies", &filter)?;

        let mut builder = QueryBuilder::<Sqlite>::new("SELECT * FROM (");
        match filters.level {
            Some(level) => {
                push_dependency_arm(&mut builder, level, project, filters.scope_id.as_ref());
            }
            None => {
                push_dependency_arm(
                    &mut builder,
                    DependencyLevel::Epic,
                    project,
                    filters.scope_id.as_ref(),
                );
                builder.push(" UNION ALL ");
                push_dependency_arm(
                    &mut builder,
                    DependencyLevel::Task,
                    project,
                    filters.scope_id.as_ref(),
                );
            }
        }
        builder.push(")");
        BY_CREATED.push_page(&mut builder, " WHERE ", &after, limit);
        let rows = builder.build().fetch_all(&mut *tx).await?;
        let mut items = Vec::with_capacity(rows.len());
        for row in &rows {
            let level: String = row.try_get("level")?;
            let level = DependencyLevel::parse(&level)
                .ok_or_else(|| StorageError::Corrupt(format!("dependencies.level: {level:?}")))?;
            items.push(dependency_from_row(level, row)?);
        }
        tx.commit().await.map_err(StorageError::from)?;
        Ok(split_page(items, limit, |dependency: &Dependency| {
            encode_cursor(
                "listDependencies",
                &filter,
                &format_ts(&dependency.created_at),
                &dependency.id.to_string(),
            )
        }))
    }
}

#[cfg(test)]
mod tests;
