use super::*;

fn settings_json(settings: &ProjectSettings) -> Result<String, DomainError> {
    serde_json::to_string(settings)
        .map_err(|err| StorageError::Corrupt(format!("settings: {err}")).into())
}

impl Store {
    pub async fn create_project(
        &self,
        ctx: CommandContext,
        input: ProjectCreate,
    ) -> Result<CommandResult<Project>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 201, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                require_capability(&actor, Capability::AdministerProject)?;
                let name = validate_required_text("name", &input.name, NAME_MAX_CHARS)?;
                let description = input.description.unwrap_or_default();
                validate_long_text("description", &description, DESCRIPTION_MAX_CHARS)?;
                let settings = input.settings.unwrap_or_default();
                let id = ProjectId::generate(now);
                let now_text = format_ts(&now);
                sqlx::query(
                    "INSERT INTO projects (id, revision, created_at, updated_at, name, \
                     description, settings, archived) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, 0)",
                )
                .bind(id.to_string())
                .bind(Revision::INITIAL.value())
                .bind(&now_text)
                .bind(&name)
                .bind(&description)
                .bind(settings_json(&settings)?)
                .execute(&mut **tx)
                .await?;

                // Every project starts with the built-in registry entries (plan/00).
                let mut pending = vec![PendingEvent::project(id, Revision::INITIAL)];
                for (key, label, runs_last) in BUILTIN_TASK_TYPES {
                    let type_id = TaskTypeId::generate(now);
                    sqlx::query(
                        "INSERT INTO task_types (id, revision, created_at, updated_at, \
                         project_id, key, label, archived, builtin, runs_last) \
                         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, 0, 1, ?7)",
                    )
                    .bind(type_id.to_string())
                    .bind(Revision::INITIAL.value())
                    .bind(&now_text)
                    .bind(id.to_string())
                    .bind(key)
                    .bind(label)
                    .bind(i64::from(runs_last))
                    .execute(&mut **tx)
                    .await?;
                    pending.push(PendingEvent::task_type(type_id, Revision::INITIAL));
                }

                let events = append_events(tx, &id, &stamp, "createProject", "", pending).await?;
                let project = find_project(tx, &id)
                    .await?
                    .ok_or_else(|| missing_after_write("project"))?;
                Ok(CommandResult {
                    value: project,
                    events,
                })
            })
        })
        .await
    }

    pub async fn update_project(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        patch: ProjectPatch,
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
                if patch.name.is_none() && patch.description.is_none() && patch.settings.is_none() {
                    return Err(DomainError::Validation {
                        field: "patch",
                        message: "at least one field must be provided".into(),
                    });
                }
                let name = match &patch.name {
                    Some(value) => validate_required_text("name", value, NAME_MAX_CHARS)?,
                    None => current.name,
                };
                let description = match patch.description {
                    Some(value) => {
                        validate_long_text("description", &value, DESCRIPTION_MAX_CHARS)?;
                        value
                    }
                    None => current.description,
                };
                let settings = patch.settings.unwrap_or(current.settings);
                let next = current.revision.next()?;
                sqlx::query(
                    "UPDATE projects SET revision = ?1, updated_at = ?2, name = ?3, \
                     description = ?4, settings = ?5 WHERE id = ?6",
                )
                .bind(next.value())
                .bind(format_ts(&now))
                .bind(&name)
                .bind(&description)
                .bind(settings_json(&settings)?)
                .bind(project.to_string())
                .execute(&mut **tx)
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "updateProject",
                    "",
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
}

#[cfg(test)]
mod tests;
