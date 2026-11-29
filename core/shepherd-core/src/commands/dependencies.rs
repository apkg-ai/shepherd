use sqlx::{AssertSqlSafe, SqliteConnection};
use uuid::Uuid;

use super::{
    CommandContext, CommandResult, PendingEvent, Stamp, append_events, epic_has_active_work,
    live_actor, missing_after_write, require_revision, task_has_active_work,
};
use crate::error::DomainError;
use crate::model::{
    ActorKind, Capability, Dependency, DependencyCreate, DependencyId, DependencyLevel, EpicId,
    ProjectId, Revision, require_capability,
};
use crate::queries::graph::{dependency_table, find_dependency};
use crate::queries::hierarchy::{epic_row, goal_row, project_archived, task_row};
use crate::storage::rows::format_ts;
use crate::storage::{StorageError, Store};
use crate::workflow::{self, AffectedScope};

// Level-normalized endpoint view: everything the shared guards need.
struct Endpoint {
    id: Uuid,
    revision: Revision,
    terminal: bool,
    proposed: bool,
    /// Owning epic (task level) or owning goal (epic level).
    scope: Uuid,
    archived: bool,
}

async fn task_endpoint(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    id: Uuid,
) -> Result<Endpoint, DomainError> {
    let task = task_row(conn, project, &crate::model::TaskId::from_uuid(id))
        .await?
        .ok_or(DomainError::NotFound)?;
    let epic = epic_row(conn, project, &task.epic_id)
        .await?
        .ok_or_else(|| StorageError::Corrupt(format!("tasks.epic_id: {}", task.epic_id)))?;
    let goal = goal_row(conn, project, &epic.goal_id)
        .await?
        .ok_or_else(|| StorageError::Corrupt(format!("epics.goal_id: {}", epic.goal_id)))?;
    Ok(Endpoint {
        id,
        revision: task.revision,
        // The dependent must be live at both levels (plan/04 base); the epic
        // terminal fold only ever gates the dependent — a terminal
        // prerequisite is allowed.
        terminal: task.status.is_terminal() || epic.status.is_terminal(),
        // Accepted means neither the task nor its owning epic is proposed (plan/04).
        proposed: task.status == crate::model::TaskStatus::Proposed
            || epic.status == crate::model::EpicStatus::Proposed,
        scope: task.epic_id.as_uuid(),
        archived: task.archived || epic.archived || goal.archived,
    })
}

async fn epic_endpoint(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    id: Uuid,
) -> Result<Endpoint, DomainError> {
    let epic = epic_row(conn, project, &crate::model::EpicId::from_uuid(id))
        .await?
        .ok_or(DomainError::NotFound)?;
    let goal = goal_row(conn, project, &epic.goal_id)
        .await?
        .ok_or_else(|| StorageError::Corrupt(format!("epics.goal_id: {}", epic.goal_id)))?;
    Ok(Endpoint {
        id,
        revision: epic.revision,
        terminal: epic.status.is_terminal(),
        proposed: epic.status == crate::model::EpicStatus::Proposed,
        scope: epic.goal_id.as_uuid(),
        archived: epic.archived || goal.archived,
    })
}

async fn load_endpoint(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    level: DependencyLevel,
    id: Uuid,
) -> Result<Endpoint, DomainError> {
    match level {
        DependencyLevel::Epic => epic_endpoint(conn, project, id).await,
        DependencyLevel::Task => task_endpoint(conn, project, id).await,
    }
}

// Guards shared by create and delete, in failure-precedence order
// (archived → terminal → active-work), after membership/capability/revision.
// The prerequisite's archived chain gates creation only: an archived
// prerequisite can never become done, so its links must stay removable or the
// live dependent is trapped forever (plan/03 guards the dependent).
async fn guard_mutation(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    level: DependencyLevel,
    dependent: &Endpoint,
    prerequisite: Option<&Endpoint>,
    now: &str,
) -> Result<(), DomainError> {
    if project_archived(conn, project).await?
        || dependent.archived
        || prerequisite.is_some_and(|endpoint| endpoint.archived)
    {
        return Err(DomainError::ArchivedScope);
    }
    // Prerequisite terminal is allowed: a done edge is immediately satisfied and
    // a cancelled one stays unmet (plan/04).
    if dependent.terminal {
        return Err(DomainError::TerminalScope);
    }
    let busy = match level {
        DependencyLevel::Task => {
            task_has_active_work(conn, crate::model::TaskId::from_uuid(dependent.id), now).await?
        }
        DependencyLevel::Epic => {
            epic_has_active_work(conn, crate::model::EpicId::from_uuid(dependent.id), now).await?
        }
    };
    if busy {
        return Err(DomainError::ActiveWork(
            "dependent work has an active claim or pending submission".into(),
        ));
    }
    Ok(())
}

// Both endpoints bump on create; the delete path passes None for an archived
// prerequisite so the frozen scope stays untouched (plan/03 one-way archive).
async fn bump_endpoints(
    conn: &mut SqliteConnection,
    level: DependencyLevel,
    stamp: &Stamp,
    dependent: &Endpoint,
    prerequisite: Option<&Endpoint>,
) -> Result<(Revision, Option<Revision>), DomainError> {
    let table = match level {
        DependencyLevel::Epic => "epics",
        DependencyLevel::Task => "tasks",
    };
    let dependent_next = dependent.revision.next()?;
    let mut updates = vec![(dependent.id, dependent_next)];
    let mut prerequisite_next = None;
    if let Some(prerequisite) = prerequisite {
        let next = prerequisite.revision.next()?;
        updates.push((prerequisite.id, next));
        prerequisite_next = Some(next);
    }
    for (id, next) in updates {
        let query = AssertSqlSafe(format!(
            "UPDATE {table} SET revision = ?1, updated_at = ?2 WHERE id = ?3"
        ));
        sqlx::query(query)
            .bind(next.value())
            .bind(format_ts(&stamp.now))
            .bind(id.to_string())
            .execute(&mut *conn)
            .await?;
    }
    Ok((dependent_next, prerequisite_next))
}

fn endpoint_events(
    level: DependencyLevel,
    dependent: &Endpoint,
    dependent_revision: Revision,
    prerequisite: &Endpoint,
    prerequisite_revision: Option<Revision>,
) -> Vec<PendingEvent> {
    let mut events = vec![match level {
        DependencyLevel::Epic => PendingEvent::epic(
            crate::model::EpicId::from_uuid(dependent.id),
            dependent_revision,
            crate::model::GoalId::from_uuid(dependent.scope),
        ),
        DependencyLevel::Task => PendingEvent::task(
            crate::model::TaskId::from_uuid(dependent.id),
            dependent_revision,
            crate::model::EpicId::from_uuid(dependent.scope),
        ),
    }];
    if let Some(prerequisite_revision) = prerequisite_revision {
        events.push(match level {
            DependencyLevel::Epic => PendingEvent::epic(
                crate::model::EpicId::from_uuid(prerequisite.id),
                prerequisite_revision,
                crate::model::GoalId::from_uuid(prerequisite.scope),
            ),
            DependencyLevel::Task => PendingEvent::task(
                crate::model::TaskId::from_uuid(prerequisite.id),
                prerequisite_revision,
                crate::model::EpicId::from_uuid(prerequisite.scope),
            ),
        });
    }
    events
}

impl Store {
    // No capability guard and no If-Match: both actor kinds add links; creation
    // reloads both ends under the project write lock instead (plan/07, plan/12).
    pub async fn create_dependency(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        input: DependencyCreate,
    ) -> Result<CommandResult<Dependency>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 201, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let level = input.level();
                let (dependent_id, prerequisite_id) = match input {
                    DependencyCreate::Epic {
                        dependent_id,
                        prerequisite_id,
                    } => (dependent_id.as_uuid(), prerequisite_id.as_uuid()),
                    DependencyCreate::Task {
                        dependent_id,
                        prerequisite_id,
                    } => (dependent_id.as_uuid(), prerequisite_id.as_uuid()),
                };
                // Membership first: missing or foreign endpoints are 404 (plan/04).
                let dependent = load_endpoint(tx, &project, level, dependent_id).await?;
                let prerequisite = load_endpoint(tx, &project, level, prerequisite_id).await?;
                let now_text = format_ts(&now);
                guard_mutation(
                    tx,
                    &project,
                    level,
                    &dependent,
                    Some(&prerequisite),
                    &now_text,
                )
                .await?;
                // Agents may only link accepted dependent work (plan/03).
                if actor.kind == ActorKind::Agent && dependent.proposed {
                    return Err(DomainError::InvalidState(
                        "agent may only add dependencies to accepted work".into(),
                    ));
                }
                if dependent.id == prerequisite.id {
                    return Err(DomainError::Validation {
                        field: "prerequisite_id",
                        message: "dependency cannot reference itself".into(),
                    });
                }
                if dependent.scope != prerequisite.scope {
                    return Err(DomainError::ScopeMismatch(match level {
                        DependencyLevel::Epic => {
                            "epic dependencies must stay inside one goal".into()
                        }
                        DependencyLevel::Task => {
                            "task dependencies must stay inside one epic".into()
                        }
                    }));
                }
                let table = dependency_table(level);
                // Domain error ahead of UNIQUE(dependent_id, prerequisite_id).
                let duplicate_check = AssertSqlSafe(format!(
                    "SELECT 1 FROM {table} WHERE dependent_id = ?1 AND prerequisite_id = ?2"
                ));
                let duplicate = sqlx::query(duplicate_check)
                    .bind(dependent.id.to_string())
                    .bind(prerequisite.id.to_string())
                    .fetch_optional(&mut **tx)
                    .await?;
                if duplicate.is_some() {
                    return Err(DomainError::Validation {
                        field: "prerequisite_id",
                        message: "dependency already exists".into(),
                    });
                }
                // Inside the serialized write transaction, so no concurrent link races a cycle in.
                if reaches(tx, table, prerequisite.id, dependent.id).await? {
                    return Err(DomainError::DependencyCycle);
                }

                let id = DependencyId::generate(now);
                let insert = AssertSqlSafe(format!(
                    "INSERT INTO {table} (id, revision, project_id, dependent_id, \
                     prerequisite_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)"
                ));
                sqlx::query(insert)
                    .bind(id.to_string())
                    .bind(Revision::INITIAL.value())
                    .bind(project.to_string())
                    .bind(dependent.id.to_string())
                    .bind(prerequisite.id.to_string())
                    .bind(&now_text)
                    .execute(&mut **tx)
                    .await?;
                // Both endpoints' structural picture changed: bump to invalidate
                // stale edits (plan/03); descendants stay untouched.
                let (dependent_next, prerequisite_next) =
                    bump_endpoints(tx, level, &stamp, &dependent, Some(&prerequisite)).await?;
                let mut pending = vec![PendingEvent::dependency(
                    id,
                    Revision::INITIAL,
                    vec![dependent.id, prerequisite.id, dependent.scope],
                )];
                pending.extend(endpoint_events(
                    level,
                    &dependent,
                    dependent_next,
                    &prerequisite,
                    prerequisite_next,
                ));
                let events =
                    append_events(tx, &project, &stamp, "createDependency", "", pending).await?;
                let created = find_dependency(tx, &project, &id)
                    .await?
                    .ok_or_else(|| missing_after_write("dependency"))?;
                Ok(CommandResult {
                    value: created,
                    events,
                })
            })
        })
        .await
    }

    /// Humans remove links; agents never remove gates (plan/03, plan/12).
    pub async fn delete_dependency(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        dependency: DependencyId,
    ) -> Result<CommandResult<()>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                // Membership precedes capability (plan/04): a foreign link is 404.
                let current = find_dependency(tx, &project, &dependency)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                require_capability(&actor, Capability::RemoveDependencyOrUnblock)?;
                require_revision(closure_ctx.expected_revision, current.revision)?;
                let level = current.level;
                let dependent = load_endpoint(tx, &project, level, current.dependent_id).await?;
                let prerequisite =
                    load_endpoint(tx, &project, level, current.prerequisite_id).await?;
                let now_text = format_ts(&now);
                // None: an archived prerequisite must not trap the live dependent.
                guard_mutation(tx, &project, level, &dependent, None, &now_text).await?;

                let delete = AssertSqlSafe(format!(
                    "DELETE FROM {} WHERE id = ?1",
                    dependency_table(level)
                ));
                sqlx::query(delete)
                    .bind(dependency.to_string())
                    .execute(&mut **tx)
                    .await?;
                // An archived prerequisite is frozen (plan/03): only the live
                // dependent bumps and emits; dependency.changed still names
                // both endpoints (plan/08 addressability).
                let (dependent_next, prerequisite_next) = bump_endpoints(
                    tx,
                    level,
                    &stamp,
                    &dependent,
                    (!prerequisite.archived).then_some(&prerequisite),
                )
                .await?;
                let mut pending = vec![PendingEvent::dependency(
                    dependency,
                    current.revision,
                    vec![dependent.id, prerequisite.id, dependent.scope],
                )];
                pending.extend(endpoint_events(
                    level,
                    &dependent,
                    dependent_next,
                    &prerequisite,
                    prerequisite_next,
                ));
                // Removing the last unmet prerequisite can complete a finished
                // dependent epic; the cascade reuses the endpoint bump above.
                if level == DependencyLevel::Epic {
                    workflow::recompute(
                        tx,
                        AffectedScope {
                            project,
                            epics: vec![EpicId::from_uuid(dependent.id)],
                        },
                        &mut pending,
                        now,
                    )
                    .await?;
                }
                let events =
                    append_events(tx, &project, &stamp, "deleteDependency", "", pending).await?;
                Ok(CommandResult { value: (), events })
            })
        })
        .await
    }
}

/// Whether `to` is reachable from `from` along dependent → prerequisite links.
async fn reaches(
    conn: &mut SqliteConnection,
    table: &str,
    from: Uuid,
    to: Uuid,
) -> Result<bool, DomainError> {
    // AssertSqlSafe: interpolates a compile-time table name only.
    let query = AssertSqlSafe(format!(
        "WITH RECURSIVE reach(id) AS (SELECT ?1 UNION \
         SELECT d.prerequisite_id FROM {table} d JOIN reach ON d.dependent_id = reach.id) \
         SELECT 1 FROM reach WHERE id = ?2 LIMIT 1"
    ));
    let found = sqlx::query(query)
        .bind(from.to_string())
        .bind(to.to_string())
        .fetch_optional(&mut *conn)
        .await?;
    Ok(found.is_some())
}

#[cfg(test)]
mod tests;
