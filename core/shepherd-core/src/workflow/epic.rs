use std::collections::BTreeSet;

use sqlx::SqliteConnection;

use crate::commands::{
    ClaimScope, PendingEvent, Stamp, revoke_active_claims, withdraw_pending_submissions,
};
use crate::error::DomainError;
use crate::model::{Counts, Epic, EpicStatus, Revision, TaskId, TaskPhase, TaskStatus};
use crate::storage::rows::{format_ts, parse_uuid};

// Auto-completion needs at least one non-waived task and every one of them done;
// the empty/all-waived shape is reserved for the owner's explicit complete (plan/04).
pub(crate) fn auto_completable(counts: Counts) -> bool {
    let required = counts.total - counts.waived;
    required >= 1 && counts.done == required
}

pub(crate) fn explicitly_completable(counts: Counts) -> bool {
    counts.total == 0 || counts.waived == counts.total
}

pub(crate) async fn block(
    conn: &mut SqliteConnection,
    stamp: &Stamp,
    epic: &Epic,
    reason: &str,
    events: &mut Vec<PendingEvent>,
) -> Result<Revision, DomainError> {
    let next = epic.revision.next()?;
    let now = format_ts(&stamp.now);
    sqlx::query(
        "UPDATE epics SET revision = ?1, updated_at = ?2, block_actor_id = ?3, \
         block_reason = ?4, block_created_at = ?2 WHERE id = ?5",
    )
    .bind(next.value())
    .bind(&now)
    .bind(stamp.actor_id.to_string())
    .bind(reason)
    .bind(epic.id.to_string())
    .execute(&mut *conn)
    .await?;
    // Every descendant claim goes, planning and review included; pending
    // submissions stay pending (plan/04). Each claim-revoked task changed
    // representation, so it gets its once-per-command bump and event.
    let closed = revoke_active_claims(conn, ClaimScope::Epic(epic.id), &now, reason).await?;
    for claim in closed.all() {
        events.push(PendingEvent::claim(
            claim.id,
            claim.task_revision,
            claim.task_id,
        ));
    }
    let tasks: Vec<TaskId> = closed.revoked.iter().map(|claim| claim.task_id).collect();
    for (task, revision) in bump_tasks(conn, &tasks, &now).await? {
        events.push(PendingEvent::task(task, revision, epic.id));
    }
    events.push(PendingEvent::epic(epic.id, next, epic.goal_id));
    Ok(next)
}

pub(crate) async fn unblock(
    conn: &mut SqliteConnection,
    stamp: &Stamp,
    epic: &Epic,
    events: &mut Vec<PendingEvent>,
) -> Result<Revision, DomainError> {
    let next = epic.revision.next()?;
    sqlx::query(
        "UPDATE epics SET revision = ?1, updated_at = ?2, block_actor_id = NULL, \
         block_reason = NULL, block_created_at = NULL WHERE id = ?3",
    )
    .bind(next.value())
    .bind(format_ts(&stamp.now))
    .bind(epic.id.to_string())
    .execute(&mut *conn)
    .await?;
    events.push(PendingEvent::epic(epic.id, next, epic.goal_id));
    Ok(next)
}

pub(crate) async fn cancel(
    conn: &mut SqliteConnection,
    stamp: &Stamp,
    epic: &Epic,
    reason: &str,
    events: &mut Vec<PendingEvent>,
) -> Result<Revision, DomainError> {
    let next = epic.revision.next()?;
    let now = format_ts(&stamp.now);
    let closed = revoke_active_claims(conn, ClaimScope::Epic(epic.id), &now, reason).await?;
    for claim in closed.all() {
        events.push(PendingEvent::claim(
            claim.id,
            claim.task_revision,
            claim.task_id,
        ));
    }
    let mut settled: BTreeSet<TaskId> = closed.revoked.iter().map(|claim| claim.task_id).collect();
    for submission in
        withdraw_pending_submissions(conn, ClaimScope::Epic(epic.id), &now, reason).await?
    {
        settled.insert(submission.task_id);
        events.push(PendingEvent::submission(
            submission.id,
            submission.revision,
            submission.task_id,
        ));
    }
    // Done descendants are preserved; every nonterminal task cancels with the
    // propagated reason (plan/04).
    let cancelled: Vec<(String, i64)> = sqlx::query_as(
        "UPDATE tasks SET revision = revision + 1, updated_at = ?1, status = ?2, phase = ?3, \
         cancellation_actor_id = ?4, cancellation_reason = ?5, cancellation_created_at = ?1 \
         WHERE epic_id = ?6 AND status NOT IN ('done', 'cancelled') RETURNING id, revision",
    )
    .bind(&now)
    .bind(TaskStatus::Cancelled.as_str())
    .bind(TaskPhase::Complete.as_str())
    .bind(stamp.actor_id.to_string())
    .bind(reason)
    .bind(epic.id.to_string())
    .fetch_all(&mut *conn)
    .await?;
    for (id, revision) in cancelled {
        let task = TaskId::from_uuid(parse_uuid("tasks.id", &id)?);
        settled.remove(&task);
        let revision = Revision::from_stored("tasks.revision", revision)?;
        events.push(PendingEvent::task(task, revision, epic.id));
    }
    // A preserved done task whose claim was revoked or submission withdrawn
    // changed representation too: same once-per-command bump as epic::block.
    let settled: Vec<TaskId> = settled.into_iter().collect();
    for (task, revision) in bump_tasks(conn, &settled, &now).await? {
        events.push(PendingEvent::task(task, revision, epic.id));
    }
    sqlx::query(
        "UPDATE epics SET revision = ?1, updated_at = ?2, status = ?3, \
         cancellation_actor_id = ?4, cancellation_reason = ?5, cancellation_created_at = ?2 \
         WHERE id = ?6",
    )
    .bind(next.value())
    .bind(&now)
    .bind(EpicStatus::Cancelled.as_str())
    .bind(stamp.actor_id.to_string())
    .bind(reason)
    .bind(epic.id.to_string())
    .execute(&mut *conn)
    .await?;
    events.push(PendingEvent::epic(epic.id, next, epic.goal_id));
    Ok(next)
}

pub(crate) async fn complete(
    conn: &mut SqliteConnection,
    stamp: &Stamp,
    epic: &Epic,
    events: &mut Vec<PendingEvent>,
) -> Result<Revision, DomainError> {
    let next = epic.revision.next()?;
    sqlx::query("UPDATE epics SET revision = ?1, updated_at = ?2, status = ?3 WHERE id = ?4")
        .bind(next.value())
        .bind(format_ts(&stamp.now))
        .bind(EpicStatus::Done.as_str())
        .bind(epic.id.to_string())
        .execute(&mut *conn)
        .await?;
    events.push(PendingEvent::epic(epic.id, next, epic.goal_id));
    Ok(next)
}

// SQLite caps bound parameters per statement (999 before 3.32, 32,766 after);
// chunked IN lists keep blockEpic safe at any task count.
const TASK_CHUNK: usize = 500;

pub(crate) async fn bump_tasks(
    conn: &mut SqliteConnection,
    tasks: &[TaskId],
    now: &str,
) -> Result<Vec<(TaskId, Revision)>, DomainError> {
    let mut bumped = Vec::new();
    for chunk in tasks.chunks(TASK_CHUNK) {
        let mut builder = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "UPDATE tasks SET revision = revision + 1, updated_at = ",
        );
        builder.push_bind(now).push(" WHERE id IN (");
        let mut separated = builder.separated(", ");
        for task in chunk {
            separated.push_bind(task.to_string());
        }
        builder.push(") RETURNING id, revision");
        let rows: Vec<(String, i64)> = builder
            .build_query_as()
            .fetch_all(&mut *conn)
            .await
            .map_err(crate::storage::StorageError::from)?;
        let parsed: Result<Vec<(TaskId, Revision)>, DomainError> = rows
            .into_iter()
            .map(|(id, revision)| {
                let task = TaskId::from_uuid(parse_uuid("tasks.id", &id)?);
                let revision = Revision::from_stored("tasks.revision", revision)?;
                Ok((task, revision))
            })
            .collect();
        bumped.extend(parsed?);
    }
    Ok(bumped)
}

#[cfg(test)]
mod tests;
