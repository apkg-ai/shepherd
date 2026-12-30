use super::*;

impl Store {
    // No capability guard: agents create epics (proposed via proposal_gate).
    pub async fn create_epic(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        goal: GoalId,
        input: EpicCreate,
    ) -> Result<CommandResult<Epic>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 201, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let proj = project_row(tx, &project)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                if proj.archived {
                    return Err(DomainError::ArchivedScope);
                }
                let goal_current = goal_row(tx, &project, &goal)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                if goal_current.archived {
                    return Err(DomainError::ArchivedScope);
                }
                let title = validate_required_text("title", &input.title, NAME_MAX_CHARS)?;
                let description = input.description.unwrap_or_default();
                validate_long_text("description", &description, DESCRIPTION_MAX_CHARS)?;
                // Agents get Proposed when proposal_gate is true; humans always get Open.
                let status = policy::initial_epic_status(actor.kind, proj.settings.proposal_gate);

                let id = EpicId::generate(now);
                let now_text = format_ts(&now);
                sqlx::query(
                    "INSERT INTO epics (id, revision, created_at, updated_at, project_id, \
                     goal_id, title, description, status, archived) \
                     VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
                )
                .bind(id.to_string())
                .bind(Revision::INITIAL.value())
                .bind(&now_text)
                .bind(project.to_string())
                .bind(goal.to_string())
                .bind(&title)
                .bind(&description)
                .bind(status.as_str())
                .execute(&mut **tx)
                .await?;
                let mut pending = vec![PendingEvent::epic(id, Revision::INITIAL, goal)];
                memory_task::insert_memory_task(
                    tx,
                    project,
                    id,
                    &proj.settings,
                    now,
                    &now_text,
                    &mut pending,
                )
                .await?;
                let events = append_events(tx, &project, &stamp, "createEpic", "", pending).await?;
                let epic = find_epic(tx, &project, &id)
                    .await?
                    .ok_or_else(|| missing_after_write("epic"))?;
                Ok(CommandResult {
                    value: epic,
                    events,
                })
            })
        })
        .await
    }

    // No capability guard: writers (agents included) edit nonterminal epics (plan/12).
    pub async fn update_epic(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        epic: EpicId,
        patch: TextPatch,
    ) -> Result<CommandResult<Epic>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                live_actor(tx, &closure_ctx.actor.id).await?;
                let current = epic_row(tx, &project, &epic)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                require_revision(closure_ctx.expected_revision, current.revision)?;
                let goal_current = goal_row(tx, &project, &current.goal_id)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                if current.archived
                    || goal_current.archived
                    || project_archived(tx, &project).await?
                {
                    return Err(DomainError::ArchivedScope);
                }
                if current.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                if patch.title.is_none() && patch.description.is_none() {
                    return Err(DomainError::Validation {
                        field: "patch",
                        message: "at least one field must be provided".into(),
                    });
                }
                let title = match &patch.title {
                    Some(value) => validate_required_text("title", value, NAME_MAX_CHARS)?,
                    None => current.title,
                };
                let description = match patch.description {
                    Some(value) => {
                        validate_long_text("description", &value, DESCRIPTION_MAX_CHARS)?;
                        value
                    }
                    None => current.description,
                };
                let next = current.revision.next()?;
                sqlx::query(
                    "UPDATE epics SET revision = ?1, updated_at = ?2, title = ?3, \
                     description = ?4 WHERE id = ?5",
                )
                .bind(next.value())
                .bind(format_ts(&now))
                .bind(&title)
                .bind(&description)
                .bind(epic.to_string())
                .execute(&mut **tx)
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "updateEpic",
                    "",
                    vec![PendingEvent::epic(epic, next, current.goal_id)],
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

    pub async fn accept_epic(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        epic: EpicId,
    ) -> Result<CommandResult<Epic>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                // Membership precedes capability (plan/04): a missing or foreign epic is 404.
                let scope = epic_scope(tx, &project, &epic).await?;
                require_capability(&actor, Capability::ResolveWork)?;
                require_revision(closure_ctx.expected_revision, scope.epic.revision)?;
                scope.ensure_unarchived()?;
                if scope.epic.status != EpicStatus::Proposed {
                    return Err(DomainError::InvalidState(format!(
                        "epic status is {} but must be proposed",
                        scope.epic.status.as_str()
                    )));
                }
                let next = scope.epic.revision.next()?;
                sqlx::query(
                    "UPDATE epics SET revision = ?1, updated_at = ?2, status = ?3 \
                     WHERE id = ?4",
                )
                .bind(next.value())
                .bind(format_ts(&now))
                .bind(EpicStatus::Open.as_str())
                .bind(epic.to_string())
                .execute(&mut **tx)
                .await?;
                // Accept runs the cascade (plan/04): tasks may already be done.
                let mut pending = vec![PendingEvent::epic(epic, next, scope.epic.goal_id)];
                workflow::recompute(
                    tx,
                    AffectedScope {
                        project,
                        epics: vec![epic],
                    },
                    &mut pending,
                    now,
                )
                .await?;
                let events = append_events(tx, &project, &stamp, "acceptEpic", "", pending).await?;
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

    // Owner or agent (plan/12): blocking needs no owner capability.
    pub async fn block_epic(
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
                live_actor(tx, &closure_ctx.actor.id).await?;
                let scope = epic_scope(tx, &project, &epic).await?;
                require_revision(closure_ctx.expected_revision, scope.epic.revision)?;
                scope.ensure_unarchived()?;
                if scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                if scope.epic.block.is_some() {
                    return Err(DomainError::InvalidState("epic is already blocked".into()));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let mut pending = Vec::new();
                workflow::epic::block(tx, &stamp, &scope.epic, &reason, &mut pending).await?;
                let events =
                    append_events(tx, &project, &stamp, "blockEpic", &reason, pending).await?;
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

    pub async fn unblock_epic(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        epic: EpicId,
    ) -> Result<CommandResult<Epic>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let scope = epic_scope(tx, &project, &epic).await?;
                require_capability(&actor, Capability::RemoveDependencyOrUnblock)?;
                require_revision(closure_ctx.expected_revision, scope.epic.revision)?;
                scope.ensure_unarchived()?;
                let Some(block) = &scope.epic.block else {
                    return Err(DomainError::InvalidState("epic is not blocked".into()));
                };
                let cleared = block.reason.clone();
                let mut pending = Vec::new();
                workflow::epic::unblock(tx, &stamp, &scope.epic, &mut pending).await?;
                // Unblocking re-evaluates children finished before the block.
                workflow::recompute(
                    tx,
                    AffectedScope {
                        project,
                        epics: vec![epic],
                    },
                    &mut pending,
                    now,
                )
                .await?;
                let events =
                    append_events(tx, &project, &stamp, "unblockEpic", &cleared, pending).await?;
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

    pub async fn cancel_epic(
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
                require_capability(&actor, Capability::ResolveWork)?;
                require_revision(closure_ctx.expected_revision, scope.epic.revision)?;
                scope.ensure_unarchived()?;
                if scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let mut pending = Vec::new();
                workflow::epic::cancel(tx, &stamp, &scope.epic, &reason, &mut pending).await?;
                let events =
                    append_events(tx, &project, &stamp, "cancelEpic", &reason, pending).await?;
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

    // Explicit completion covers the empty and all-waived shapes only; every
    // other epic completes through the cascade (plan/04).
    pub async fn complete_epic(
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
                require_capability(&actor, Capability::ResolveWork)?;
                require_revision(closure_ctx.expected_revision, scope.epic.revision)?;
                scope.ensure_unarchived()?;
                if scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                if scope.epic.status == EpicStatus::Proposed {
                    return Err(DomainError::InvalidState(
                        "epic is proposed and must be accepted first".into(),
                    ));
                }
                if scope.epic.block.is_some() {
                    return Err(DomainError::InvalidState("epic is blocked".into()));
                }
                let snapshot =
                    workflow::eligibility::load_epic_snapshots(tx, &project, &[epic], now)
                        .await?
                        .remove(&epic)
                        .ok_or_else(|| {
                            DomainError::from(StorageError::Corrupt(
                                "epic snapshot missing during completion checks".into(),
                            ))
                        })?;
                if !snapshot
                    .epic_prereqs
                    .iter()
                    .all(|(_, status)| *status == EpicStatus::Done)
                {
                    return Err(DomainError::InvalidState(
                        "epic prerequisites are not all done".into(),
                    ));
                }
                if !workflow::epic::explicitly_completable(snapshot.epic.task_counts) {
                    return Err(DomainError::InvalidState(
                        "epic has non-waived tasks; completion is automatic".into(),
                    ));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let mut pending = Vec::new();
                workflow::epic::complete(tx, &stamp, &scope.epic, &mut pending).await?;
                let dependents = workflow::dependents_of(tx, &[epic]).await?;
                workflow::recompute(
                    tx,
                    AffectedScope {
                        project,
                        epics: dependents,
                    },
                    &mut pending,
                    now,
                )
                .await?;
                let events =
                    append_events(tx, &project, &stamp, "completeEpic", &reason, pending).await?;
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
}

#[cfg(test)]
mod tests;
