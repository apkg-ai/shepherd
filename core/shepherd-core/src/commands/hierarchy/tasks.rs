use super::*;

impl Store {
    // No capability guard: agents create tasks (proposed via proposal_gate).
    pub async fn create_task(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        epic: EpicId,
        input: TaskCreate,
    ) -> Result<CommandResult<Task>, DomainError> {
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
                let epic_current = epic_row(tx, &project, &epic)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                if epic_current.archived {
                    return Err(DomainError::ArchivedScope);
                }
                let goal_current = goal_row(tx, &project, &epic_current.goal_id)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                if goal_current.archived {
                    return Err(DomainError::ArchivedScope);
                }
                if epic_current.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                let title = validate_required_text("title", &input.title, NAME_MAX_CHARS)?;

                // Validate format before DB lookup; safe to echo in errors after this.
                let validated_key = validate_type_key(&input.type_key)?;
                let type_check: Option<(i64,)> = sqlx::query_as(
                    "SELECT archived FROM task_types WHERE project_id = ?1 AND key = ?2",
                )
                .bind(project.to_string())
                .bind(&validated_key)
                .fetch_optional(&mut **tx)
                .await?;
                match type_check {
                    None => {
                        return Err(DomainError::Validation {
                            field: "type_key",
                            message: format!("task type '{validated_key}' does not exist"),
                        });
                    }
                    Some((1,)) => {
                        return Err(DomainError::Validation {
                            field: "type_key",
                            message: format!("task type '{validated_key}' is archived"),
                        });
                    }
                    _ => {}
                }

                let resolved = policy::resolve_task_policy(&proj.settings, actor.kind, &input)?;
                // Extract description after policy resolution to avoid cloning input.
                let description = input.description.unwrap_or_default();
                validate_long_text("description", &description, DESCRIPTION_MAX_CHARS)?;
                let phase = policy::initial_phase(resolved.planning_required);
                let status = policy::initial_status(actor.kind, proj.settings.proposal_gate);

                let id = TaskId::generate(now);
                let now_text = format_ts(&now);
                sqlx::query(
                    "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, \
                     epic_id, title, description, type_key, status, phase, \
                     planning_required, plan_review, work_review, archived, attempt_count) \
                     VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, 0)",
                )
                .bind(id.to_string())
                .bind(Revision::INITIAL.value())
                .bind(&now_text)
                .bind(project.to_string())
                .bind(epic.to_string())
                .bind(&title)
                .bind(&description)
                .bind(&validated_key)
                .bind(status.as_str())
                .bind(phase.as_str())
                .bind(i64::from(resolved.planning_required))
                .bind(resolved.plan_review.as_str())
                .bind(resolved.work_review.as_str())
                .execute(&mut **tx)
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "createTask",
                    "",
                    vec![PendingEvent::task(id, Revision::INITIAL, epic)],
                )
                .await?;
                let task = find_task(tx, &project, &id)
                    .await?
                    .ok_or_else(|| missing_after_write("task"))?;
                Ok(CommandResult {
                    value: task,
                    events,
                })
            })
        })
        .await
    }

    pub async fn update_task(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        task: TaskId,
        patch: TaskPatch,
    ) -> Result<CommandResult<Task>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let current = task_row(tx, &project, &task)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                // Capability before revision (plan/04 failure precedence).
                let has_policy_change = patch.planning_required.is_some()
                    || patch.plan_review.is_some()
                    || patch.work_review.is_some();
                if has_policy_change {
                    require_capability(&actor, Capability::LowerRequirements)?;
                }
                require_revision(closure_ctx.expected_revision, current.revision)?;
                let proj = project_row(tx, &project)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                let epic_current = epic_row(tx, &project, &current.epic_id)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                let goal_current = goal_row(tx, &project, &epic_current.goal_id)
                    .await?
                    .ok_or(DomainError::NotFound)?;
                if current.archived
                    || epic_current.archived
                    || goal_current.archived
                    || proj.archived
                {
                    return Err(DomainError::ArchivedScope);
                }
                if current.status.is_terminal() || epic_current.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                // No edit while a claim is held or a review is pending (plan/03).
                let now_text = format_ts(&now);
                if task_has_active_work(tx, task, &now_text).await? {
                    return Err(DomainError::ActiveWork(
                        "task has an active claim or pending submission".into(),
                    ));
                }
                if patch.is_empty() {
                    return Err(DomainError::Validation {
                        field: "patch",
                        message: "at least one field must be provided".into(),
                    });
                }

                let title = match &patch.title {
                    Some(value) => validate_required_text("title", value, NAME_MAX_CHARS)?,
                    None => current.title.clone(),
                };
                let description = match &patch.description {
                    Some(value) => {
                        validate_long_text("description", value, DESCRIPTION_MAX_CHARS)?;
                        value.clone()
                    }
                    None => current.description.clone(),
                };
                let type_key = match &patch.type_key {
                    Some(new_key) => {
                        let validated = validate_type_key(new_key)?;
                        let type_check: Option<(i64,)> = sqlx::query_as(
                            "SELECT archived FROM task_types \
                             WHERE project_id = ?1 AND key = ?2",
                        )
                        .bind(project.to_string())
                        .bind(&validated)
                        .fetch_optional(&mut **tx)
                        .await?;
                        match type_check {
                            None => {
                                return Err(DomainError::Validation {
                                    field: "type_key",
                                    message: format!("task type '{validated}' does not exist"),
                                });
                            }
                            Some((1,)) => {
                                return Err(DomainError::Validation {
                                    field: "type_key",
                                    message: format!("task type '{validated}' is archived"),
                                });
                            }
                            _ => {}
                        }
                        validated
                    }
                    None => current.type_key.clone(),
                };
                let planning_required =
                    patch.planning_required.unwrap_or(current.planning_required);
                let plan_review = patch.plan_review.unwrap_or(current.plan_review);
                let work_review = patch.work_review.unwrap_or(current.work_review);
                // Only enforce agent floor when the patch touches policy fields;
                // an agent renaming a human-lowered task must not be rejected.
                if has_policy_change {
                    policy::validate_policy_update(
                        &proj.settings,
                        actor.kind,
                        planning_required,
                        plan_review,
                        work_review,
                    )?;
                }

                // Actual value change (not mere presence) triggers phase reset.
                let policy_actually_changed = description != current.description
                    || planning_required != current.planning_required
                    || plan_review != current.plan_review
                    || work_review != current.work_review;
                let phase = if policy_actually_changed {
                    policy::initial_phase(planning_required)
                } else {
                    current.phase
                };

                let next = current.revision.next()?;
                sqlx::query(
                    "UPDATE tasks SET revision = ?1, updated_at = ?2, title = ?3, \
                     description = ?4, type_key = ?5, planning_required = ?6, \
                     plan_review = ?7, work_review = ?8, phase = ?9, \
                     selected_plan_revision_id = CASE WHEN ?10 THEN NULL \
                        ELSE selected_plan_revision_id END, \
                     accepted_plan_submission_id = CASE WHEN ?10 THEN NULL \
                        ELSE accepted_plan_submission_id END \
                     WHERE id = ?11",
                )
                .bind(next.value())
                .bind(format_ts(&now))
                .bind(&title)
                .bind(&description)
                .bind(&type_key)
                .bind(i64::from(planning_required))
                .bind(plan_review.as_str())
                .bind(work_review.as_str())
                .bind(phase.as_str())
                .bind(policy_actually_changed)
                .bind(task.to_string())
                .execute(&mut **tx)
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "updateTask",
                    "",
                    vec![PendingEvent::task(task, next, current.epic_id)],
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

    pub async fn accept_task(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        task: TaskId,
    ) -> Result<CommandResult<Task>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                // Membership precedes capability (plan/04): a missing or foreign task is 404.
                let scope = task_scope(tx, &project, &task).await?;
                require_capability(&actor, Capability::ResolveWork)?;
                require_revision(closure_ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                if scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                if scope.task.status != crate::model::TaskStatus::Proposed {
                    return Err(DomainError::InvalidState(format!(
                        "task status is {} but must be proposed",
                        scope.task.status.as_str()
                    )));
                }
                let next = scope.task.revision.next()?;
                sqlx::query(
                    "UPDATE tasks SET revision = ?1, updated_at = ?2, status = ?3 \
                     WHERE id = ?4",
                )
                .bind(next.value())
                .bind(format_ts(&now))
                .bind(TaskStatus::Open.as_str())
                .bind(task.to_string())
                .execute(&mut **tx)
                .await?;
                // The plan/04 cascade is provably a no-op here: counts already
                // include proposed tasks and task blocks never gate epic
                // completion, so accepting a task cannot flip any epic state.
                let pending = vec![PendingEvent::task(task, next, scope.task.epic_id)];
                let events = append_events(tx, &project, &stamp, "acceptTask", "", pending).await?;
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

    // Owner or agent (plan/12): blocking needs no owner capability.
    pub async fn block_task(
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
                live_actor(tx, &closure_ctx.actor.id).await?;
                let scope = task_scope(tx, &project, &task).await?;
                require_revision(closure_ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                if scope.task.status.is_terminal() || scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                if scope.task.block.is_some() {
                    return Err(DomainError::InvalidState("task is already blocked".into()));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let mut pending = Vec::new();
                workflow::task::block(tx, &stamp, &scope.task, &reason, &mut pending).await?;
                let events =
                    append_events(tx, &project, &stamp, "blockTask", &reason, pending).await?;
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

    pub async fn unblock_task(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        task: TaskId,
    ) -> Result<CommandResult<Task>, DomainError> {
        let closure_ctx = ctx.clone();
        self.idempotent_command(&ctx, 200, move |tx, now| {
            Box::pin(async move {
                let stamp = closure_ctx.stamp(now);
                let actor = live_actor(tx, &closure_ctx.actor.id).await?;
                let scope = task_scope(tx, &project, &task).await?;
                require_capability(&actor, Capability::RemoveDependencyOrUnblock)?;
                require_revision(closure_ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                let Some(block) = &scope.task.block else {
                    return Err(DomainError::InvalidState("task is not blocked".into()));
                };
                // The unblock event preserves the cleared block reason (plan/08).
                let cleared = block.reason.clone();
                // The plan/04 cascade is provably a no-op here: a task block
                // never gates epic completion, so clearing it cannot flip any
                // epic state.
                let mut pending = Vec::new();
                workflow::task::unblock(tx, &stamp, &scope.task, &mut pending).await?;
                let events =
                    append_events(tx, &project, &stamp, "unblockTask", &cleared, pending).await?;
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

    pub async fn cancel_task(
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
                require_capability(&actor, Capability::ResolveWork)?;
                require_revision(closure_ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                if scope.task.status.is_terminal() || scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let mut pending = Vec::new();
                workflow::task::cancel(tx, &stamp, &scope.task, &reason, &mut pending).await?;
                let events =
                    append_events(tx, &project, &stamp, "cancelTask", &reason, pending).await?;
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

    pub async fn waive_task(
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
                require_capability(&actor, Capability::ResolveWork)?;
                require_revision(closure_ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                if scope.epic.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                if scope.task.status != TaskStatus::Cancelled {
                    return Err(DomainError::InvalidState(format!(
                        "task status is {} but must be cancelled",
                        scope.task.status.as_str()
                    )));
                }
                if scope.task.waiver.is_some() {
                    return Err(DomainError::InvalidState("task is already waived".into()));
                }
                let reason = validate_required_text("reason", &reason, REASON_MAX_CHARS)?;
                let mut pending = Vec::new();
                workflow::task::waive(tx, &stamp, &scope.task, &reason, &mut pending).await?;
                // The waiver changes the epic's completion denominator: bump it
                // once here; the cascade reuses this revision if it completes.
                let epic_next = scope.epic.revision.next()?;
                sqlx::query("UPDATE epics SET revision = ?1, updated_at = ?2 WHERE id = ?3")
                    .bind(epic_next.value())
                    .bind(format_ts(&now))
                    .bind(scope.task.epic_id.to_string())
                    .execute(&mut **tx)
                    .await?;
                pending.push(PendingEvent::epic(
                    scope.task.epic_id,
                    epic_next,
                    scope.epic.goal_id,
                ));
                workflow::recompute(
                    tx,
                    AffectedScope {
                        project,
                        epics: vec![scope.task.epic_id],
                    },
                    &mut pending,
                    now,
                )
                .await?;
                let events =
                    append_events(tx, &project, &stamp, "waiveTask", &reason, pending).await?;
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

    // Test-only driver for the done transition and cascade; production path is reportClaim.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn complete_task_for_test(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        task: TaskId,
    ) -> Result<CommandResult<Task>, DomainError> {
        self.domain_transaction(move |tx, now| {
            Box::pin(async move {
                let stamp = ctx.stamp(now);
                live_actor(tx, &ctx.actor.id).await?;
                let scope = task_scope(tx, &project, &task).await?;
                require_revision(ctx.expected_revision, scope.task.revision)?;
                scope.ensure_unarchived()?;
                if scope.task.status.is_terminal() {
                    return Err(DomainError::TerminalScope);
                }
                // A blocked task can never report done in production; epic-level
                // blocks stay permitted so tests can build the reachable
                // children-done-before-block state.
                if scope.task.block.is_some() {
                    return Err(DomainError::InvalidState("task is blocked".into()));
                }
                let mut pending = Vec::new();
                workflow::task::complete(tx, &stamp, &scope.task, &mut pending).await?;
                workflow::recompute(
                    tx,
                    AffectedScope {
                        project,
                        epics: vec![scope.task.epic_id],
                    },
                    &mut pending,
                    now,
                )
                .await?;
                let events = append_events(
                    tx,
                    &project,
                    &stamp,
                    "system.test.completeTask",
                    "",
                    pending,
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
