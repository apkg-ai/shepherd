use super::*;

impl Store {
    pub async fn create_task_type(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        input: TaskTypeCreate,
    ) -> Result<CommandResult<TaskType>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 201, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let scope_archived = project_archived(tx, &project).await?;
                require_capability(&actor, Capability::AdministerProject)?;
                if scope_archived {
                    return Err(DomainError::ArchivedScope);
                }
                let key = validate_type_key(&input.key)?;
                let label = validate_type_label(&input.label)?;
                let requires_pull_request = input.requires_pull_request.unwrap_or(false);
                let runs_last = input.runs_last.unwrap_or(false);
                // Domain error ahead of UNIQUE(project_id, key); the constraint is the backstop.
                let duplicate =
                    sqlx::query("SELECT 1 FROM task_types WHERE project_id = ?1 AND key = ?2")
                        .bind(project.to_string())
                        .bind(&key)
                        .fetch_optional(&mut **tx)
                        .await?;
                if duplicate.is_some() {
                    return Err(DomainError::DuplicateTaskTypeKey { key });
                }
                let id = TaskTypeId::generate(now);
                sqlx::query(
                    "INSERT INTO task_types (id, revision, created_at, updated_at, project_id, \
                     key, label, archived, builtin, requires_pull_request, runs_last) \
                     VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, 0, 0, ?7, ?8)",
                )
                .bind(id.to_string())
                .bind(Revision::INITIAL.value())
                .bind(format_ts(&now))
                .bind(project.to_string())
                .bind(&key)
                .bind(&label)
                .bind(i64::from(requires_pull_request))
                .bind(i64::from(runs_last))
                .execute(&mut **tx)
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "createTaskType",
                    "",
                    vec![PendingEvent::task_type(id, Revision::INITIAL)],
                )
                .await?;
                let task_type = find_task_type(tx, &project, &id)
                    .await?
                    .ok_or_else(|| missing_after_write("task type"))?;
                Ok(CommandResult {
                    value: task_type,
                    events,
                })
            })
        })
        .await
    }

    // Keys are immutable; the patch covers label, archived, requires_pull_request
    // and runs_last (contract TaskTypePatch). task_types has no lifecycle
    // columns, archived is a flag.
    pub async fn update_task_type(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        task_type: TaskTypeId,
        patch: TaskTypePatch,
    ) -> Result<CommandResult<TaskType>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let current = find_task_type(tx, &project, &task_type)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                require_capability(&actor, Capability::AdministerProject)?;
                require_revision(closure_ctx.expected_revision, current.revision)?;
                if current.archived || project_archived(tx, &project).await? {
                    return Err(DomainError::ArchivedScope);
                }
                if patch.label.is_none()
                    && patch.archived.is_none()
                    && patch.requires_pull_request.is_none()
                    && patch.runs_last.is_none()
                {
                    return Err(DomainError::Validation {
                        field: "patch",
                        message: "at least one field must be provided".into(),
                    });
                }
                if patch.archived == Some(false) {
                    return Err(DomainError::Validation {
                        field: "archived",
                        message: "archive is one-way and cannot be cleared".into(),
                    });
                }
                let label = match &patch.label {
                    Some(value) => validate_type_label(value)?,
                    None => current.label,
                };
                let requires_pull_request = patch
                    .requires_pull_request
                    .unwrap_or(current.requires_pull_request);
                let runs_last = patch.runs_last.unwrap_or(current.runs_last);
                let next = current.revision.next()?;
                sqlx::query(
                    "UPDATE task_types SET revision = ?1, updated_at = ?2, label = ?3, \
                     archived = ?4, requires_pull_request = ?5, runs_last = ?6 WHERE id = ?7",
                )
                .bind(next.value())
                .bind(format_ts(&now))
                .bind(&label)
                .bind(i64::from(patch.archived.unwrap_or(false)))
                .bind(i64::from(requires_pull_request))
                .bind(i64::from(runs_last))
                .bind(task_type.to_string())
                .execute(&mut **tx)
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "updateTaskType",
                    "",
                    vec![PendingEvent::task_type(task_type, next)],
                )
                .await?;
                let updated = find_task_type(tx, &project, &task_type)
                    .await?
                    .ok_or_else(|| missing_after_write("task type"))?;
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
