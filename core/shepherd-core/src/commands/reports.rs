use sqlx::SqliteConnection;
use uuid::Uuid;

use crate::error::DomainError;
use crate::lease;
use crate::model::{
    ActorId, ClaimPhase, ClaimStatus, DocumentKind, ProjectId, ReportInput, ReviewPolicy, Session,
    SessionOutcome, TaskId, TaskPhase, validate_report_input,
};
use crate::queries::hierarchy::{task_row, task_type_requires_pull_request};
use crate::storage::Store;
use crate::storage::rows::format_ts;
use crate::workflow;

use super::claims::{load_claim_row, reconcile_task_claims};
use super::content::{require_output_kinds, selected_plan_revision, task_owned_revision_kinds};
use super::{
    CommandContext, PendingEvent, Replay, Stamp, append_events, missing_after_write, task_scope,
};

/// Submissions are accepted inline under policy none, pending otherwise.
fn submission_status(policy: ReviewPolicy) -> &'static str {
    if policy == ReviewPolicy::None {
        "accepted"
    } else {
        "pending"
    }
}

impl Store {
    pub async fn report_claim(
        &self,
        ctx: CommandContext,
        project: ProjectId,
        claim_id: Uuid,
        lease_token: &str,
        input: ReportInput,
        request_hash: &str,
    ) -> Result<Replay<Session>, DomainError> {
        let actor_id = ctx.actor.id;
        let command_id = ctx.command_id;
        let token = lease_token.to_string();
        let actor = ctx.actor.clone();

        #[cfg(any(test, feature = "test-support"))]
        let fp = self.failpoint.load(std::sync::atomic::Ordering::Relaxed);

        self.idempotent_transaction(&ctx, request_hash, 201, move |tx, now| {
            Box::pin(async move {
                let mut input = input;
                let now_text = format_ts(&now);

                let initial = load_claim_row(tx, &claim_id, &project).await?;
                // one_active_claim_per_task: this reconcile can only expire the
                // reported claim itself, making the reloaded row reject it.
                reconcile_task_claims(tx, initial.task_id, &now_text).await?;
                // Re-load: the claim may have been reconciled to expired.
                let row = load_claim_row(tx, &claim_id, &project).await?;

                if row.actor_id != actor_id {
                    return Err(DomainError::LeaseInvalid);
                }
                if !lease::verify_lease(&token, &row.lease_hash) {
                    return Err(DomainError::LeaseInvalid);
                }
                if row.status != ClaimStatus::Active.as_str() {
                    return Err(DomainError::LeaseInvalid);
                }

                validate_report_input(&input)?;
                if input.learnings.as_deref().is_some_and(|value| !value.is_empty())
                    && (input.outcome != SessionOutcome::Succeeded
                        || row.phase != ClaimPhase::Execute)
                {
                    return Err(DomainError::Validation {
                        field: "learnings",
                        message: "only a succeeded execute report may record learnings".into(),
                    });
                }
                let scope = task_scope(tx, &project, &row.task_id).await?;
                scope.ensure_unarchived()?;
                let expected_phase = match row.phase {
                    ClaimPhase::Plan => TaskPhase::Planning,
                    ClaimPhase::Execute => TaskPhase::Execution,
                    // sessions.phase only stores plan|execute; review claims
                    // conclude via reviewSubmission or release/expiry.
                    ClaimPhase::Review => {
                        return Err(DomainError::InvalidState(
                            "review claims do not report".into(),
                        ));
                    }
                };
                if scope.task.phase != expected_phase {
                    return Err(DomainError::InvalidState(format!(
                        "claim phase {} does not match task phase {}",
                        row.phase.as_str(),
                        scope.task.phase.as_str()
                    )));
                }

                // Duplicates pass the wire contract but must not reach the
                // session row or the ownership query.
                let mut seen = std::collections::HashSet::new();
                input.document_revision_ids.retain(|id| seen.insert(*id));
                let cited_kinds = task_owned_revision_kinds(
                    tx,
                    &project,
                    &row.task_id,
                    &input.document_revision_ids,
                )
                .await?;

                if input.outcome == SessionOutcome::Succeeded {
                    if row.phase == ClaimPhase::Execute {
                        require_output_kinds(&cited_kinds)?;
                        // The output-kind 422 above wins when both rules fail.
                        if task_type_requires_pull_request(tx, &project, &scope.task.type_key)
                            .await?
                            && input
                                .pull_request_url
                                .as_deref()
                                .unwrap_or_default()
                                .is_empty()
                        {
                            return Err(DomainError::Validation {
                                field: "pull_request_url",
                                message: "must be provided for a task type that requires a \
                                          pull request"
                                    .into(),
                            });
                        }
                    }
                    if row.phase == ClaimPhase::Plan {
                        // The missing selection is task state, not a request field.
                        let selected = selected_plan_revision(tx, row.task_id).await?;
                        let Some(selected) = selected else {
                            return Err(DomainError::InvalidState(
                                "successful plan report requires a selected task plan; \
                                 call selectTaskPlan first"
                                    .into(),
                            ));
                        };
                        if !input.document_revision_ids.contains(&selected) {
                            return Err(DomainError::Validation {
                                field: "document_revision_ids",
                                message: "must include the selected plan revision".into(),
                            });
                        }
                        // selectTaskPlan already enforces plan-kind at write
                        // time; recheck here so a future writer of the column
                        // cannot smuggle a non-plan selection into acceptance.
                        if cited_kinds.get(&selected) != Some(&DocumentKind::Plan) {
                            return Err(DomainError::InvalidState(
                                "the selected task plan revision no longer references a \
                                 plan document"
                                    .into(),
                            ));
                        }
                    }
                }

                sqlx::query(
                    "UPDATE claims SET status = 'reported', closed_at = ?1, \
                     close_reason = '' WHERE id = ?2",
                )
                .bind(&now_text)
                .bind(claim_id.to_string())
                .execute(&mut **tx)
                .await?;

                #[cfg(any(test, feature = "test-support"))]
                crate::storage::failpoint::hit(fp, crate::storage::failpoint::AFTER_LEASE_CLOSE)
                    .await?;

                let session_id = crate::model::new_v7(now);
                let doc_rev_json: Vec<String> = input
                    .document_revision_ids
                    .iter()
                    .map(Uuid::to_string)
                    .collect();
                let doc_rev_text = serde_json::to_string(&doc_rev_json)
                    .map_err(|e| crate::storage::StorageError::Corrupt(e.to_string()))?;
                let links_text = serde_json::to_string(&input.links)
                    .map_err(|e| crate::storage::StorageError::Corrupt(e.to_string()))?;

                sqlx::query(
                    "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, \
                     started_at, ended_at, outcome, summary, failure_reason, \
                     pull_request_url, client, client_session_id, learnings, \
                     document_revision_ids, links) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                )
                .bind(session_id.to_string())
                .bind(row.task_id.to_string())
                .bind(claim_id.to_string())
                .bind(actor_id.to_string())
                .bind(row.phase.as_str())
                .bind(format_ts(&row.acquired_at))
                .bind(&now_text)
                .bind(input.outcome.as_str())
                .bind(&input.summary)
                .bind(&input.failure_reason)
                .bind(input.pull_request_url.as_deref().unwrap_or_default())
                .bind(input.client.as_deref().unwrap_or_default())
                .bind(input.client_session_id.as_deref().unwrap_or_default())
                .bind(input.learnings.as_deref().unwrap_or_default())
                .bind(&doc_rev_text)
                .bind(&links_text)
                .execute(&mut **tx)
                .await?;

                #[cfg(any(test, feature = "test-support"))]
                crate::storage::failpoint::hit(fp, crate::storage::failpoint::AFTER_SESSION_INSERT)
                    .await?;

                let mut pending = Vec::new();
                let context_revision = scope.task.revision.value();
                let mut submission_id: Option<Uuid> = None;
                let mut did_complete = false;

                // idempotent_transaction re-checks the actor inside this
                // transaction, so the context snapshot is safe here.
                let stamp = Stamp {
                    actor_id: actor.id,
                    command_id,
                    now,
                };

                match (row.phase, input.outcome) {
                    (ClaimPhase::Plan, SessionOutcome::Failed) => {
                        sqlx::query(
                            "UPDATE tasks SET revision = revision + 1, updated_at = ?1 \
                             WHERE id = ?2",
                        )
                        .bind(&now_text)
                        .bind(row.task_id.to_string())
                        .execute(&mut **tx)
                        .await?;
                    }
                    (ClaimPhase::Plan, SessionOutcome::Succeeded) => {
                        let sub_id = crate::model::new_v7(now);
                        let review_policy = scope.task.plan_review;
                        let sub_status = submission_status(review_policy);
                        let next_phase = if review_policy == ReviewPolicy::None {
                            TaskPhase::Execution
                        } else {
                            TaskPhase::PlanReview
                        };

                        insert_submission(
                            tx,
                            &SubmissionRow {
                                id: sub_id,
                                now: &now_text,
                                task_id: row.task_id,
                                kind: "plan",
                                producer_id: actor_id,
                                document_revision_ids_json: &doc_rev_text,
                                session_id,
                                policy: review_policy,
                                status: sub_status,
                                context_revision,
                            },
                        )
                        .await?;

                        // Policy none accepts inline; the accepted submission id
                        // is only written for that policy. The selection itself
                        // was persisted earlier by selectTaskPlan.
                        sqlx::query(
                            "UPDATE tasks SET revision = revision + 1, updated_at = ?1, \
                             phase = ?2, accepted_plan_submission_id = ?3 WHERE id = ?4",
                        )
                        .bind(&now_text)
                        .bind(next_phase.as_str())
                        .bind((review_policy == ReviewPolicy::None).then_some(sub_id.to_string()))
                        .bind(row.task_id.to_string())
                        .execute(&mut **tx)
                        .await?;

                        submission_id = Some(sub_id);
                    }
                    (ClaimPhase::Execute, SessionOutcome::Failed) => {
                        sqlx::query(
                            "UPDATE tasks SET revision = revision + 1, updated_at = ?1, \
                             attempt_count = attempt_count + 1 WHERE id = ?2",
                        )
                        .bind(&now_text)
                        .bind(row.task_id.to_string())
                        .execute(&mut **tx)
                        .await?;
                    }
                    (ClaimPhase::Execute, SessionOutcome::Succeeded) => {
                        let sub_id = crate::model::new_v7(now);
                        let review_policy = scope.task.work_review;
                        let sub_status = submission_status(review_policy);

                        insert_submission(
                            tx,
                            &SubmissionRow {
                                id: sub_id,
                                now: &now_text,
                                task_id: row.task_id,
                                kind: "work",
                                producer_id: actor_id,
                                document_revision_ids_json: &doc_rev_text,
                                session_id,
                                policy: review_policy,
                                status: sub_status,
                                context_revision,
                            },
                        )
                        .await?;

                        if review_policy == ReviewPolicy::None {
                            // Increment attempt_count separately; complete()
                            // owns the done/complete transition and revision bump.
                            sqlx::query(
                                "UPDATE tasks SET attempt_count = attempt_count + 1 \
                                 WHERE id = ?1",
                            )
                            .bind(row.task_id.to_string())
                            .execute(&mut **tx)
                            .await?;
                            let refreshed = task_row(tx, &project, &row.task_id)
                                .await?
                                .ok_or_else(|| missing_after_write("task"))?;
                            workflow::task::complete(tx, &stamp, &refreshed, &mut pending).await?;
                            did_complete = true;
                        } else {
                            sqlx::query(
                                "UPDATE tasks SET revision = revision + 1, updated_at = ?1, \
                                 phase = ?2, attempt_count = attempt_count + 1 WHERE id = ?3",
                            )
                            .bind(&now_text)
                            .bind(TaskPhase::WorkReview.as_str())
                            .bind(row.task_id.to_string())
                            .execute(&mut **tx)
                            .await?;
                        }

                        submission_id = Some(sub_id);
                    }
                    (ClaimPhase::Review, _) => {
                        // Defense in depth: the expected_phase guard above
                        // already rejects this; reordering must not panic.
                        return Err(DomainError::InvalidState(
                            "review claims do not report".into(),
                        ));
                    }
                }

                #[cfg(any(test, feature = "test-support"))]
                crate::storage::failpoint::hit(fp, crate::storage::failpoint::AFTER_TASK_UPDATE)
                    .await?;

                if did_complete {
                    workflow::recompute(
                        tx,
                        workflow::AffectedScope {
                            project,
                            epics: vec![scope.task.epic_id],
                        },
                        &mut pending,
                        now,
                    )
                    .await?;
                }

                // complete() already pushed a task event; all other paths push here.
                if !did_complete {
                    let updated = task_row(tx, &project, &row.task_id)
                        .await?
                        .ok_or_else(|| missing_after_write("task"))?;
                    pending.push(PendingEvent::task(
                        row.task_id,
                        updated.revision,
                        scope.task.epic_id,
                    ));
                }

                pending.push(PendingEvent::claim(
                    claim_id,
                    row.task_revision,
                    row.task_id,
                ));
                if let Some(sub_id) = submission_id {
                    pending.push(PendingEvent::submission(sub_id, 1, row.task_id));
                }
                pending.push(PendingEvent::session(session_id, row.task_id));

                append_events(tx, &project, &stamp, "reportClaim", "", pending).await?;

                #[cfg(any(test, feature = "test-support"))]
                crate::storage::failpoint::hit(fp, crate::storage::failpoint::AFTER_EVENT_INSERT)
                    .await?;

                Ok(Session {
                    id: session_id,
                    task_id: row.task_id,
                    claim_id,
                    actor_id,
                    phase: row.phase,
                    started_at: row.acquired_at,
                    ended_at: now,
                    outcome: input.outcome,
                    summary: input.summary,
                    failure_reason: input.failure_reason,
                    pull_request_url: input.pull_request_url.unwrap_or_default(),
                    client: input.client.unwrap_or_default(),
                    client_session_id: input.client_session_id.unwrap_or_default(),
                    learnings: input.learnings.unwrap_or_default(),
                    document_revision_ids: input.document_revision_ids,
                    links: input.links,
                })
            })
        })
        .await
    }
}

struct SubmissionRow<'a> {
    id: Uuid,
    now: &'a str,
    task_id: TaskId,
    kind: &'a str,
    producer_id: ActorId,
    document_revision_ids_json: &'a str,
    session_id: Uuid,
    policy: ReviewPolicy,
    status: &'a str,
    context_revision: i64,
}

async fn insert_submission(
    conn: &mut SqliteConnection,
    row: &SubmissionRow<'_>,
) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO submissions (id, revision, created_at, updated_at, task_id, kind, \
         producer_id, document_revision_ids, session_id, policy, status, \
         created_context_revision) \
         VALUES (?1, 1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )
    .bind(row.id.to_string())
    .bind(row.now)
    .bind(row.task_id.to_string())
    .bind(row.kind)
    .bind(row.producer_id.to_string())
    .bind(row.document_revision_ids_json)
    .bind(row.session_id.to_string())
    .bind(row.policy.as_str())
    .bind(row.status)
    .bind(row.context_revision)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
