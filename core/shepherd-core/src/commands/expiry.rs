use std::collections::BTreeMap;

use super::{PendingEvent, Stamp, append_events};
use crate::error::DomainError;
use crate::model::{ActorId, CommandId, ProjectId, TaskId};
use crate::storage::Store;
use crate::storage::rows::{format_ts, parse_uuid};

const EXPIRE_ACTION: &str = "system.expire";

impl Store {
    /// Closes up to `batch` active claims whose lease has run out and returns
    /// how many closed; a full batch means more may remain. Reads already
    /// treat them as inactive, so tasks keep their representation and only
    /// claim.changed is recorded (plan/04).
    pub async fn sweep_expired_claims(&self, batch: u32) -> Result<usize, DomainError> {
        #[cfg(any(test, feature = "test-support"))]
        crate::storage::failpoint::check(
            self.failpoint.load(std::sync::atomic::Ordering::Relaxed),
            crate::storage::failpoint::SWEEP,
        )?;
        self.domain_transaction(move |tx, now| {
            Box::pin(async move {
                let now_text = format_ts(&now);
                let expired: Vec<(String, String, i64, String)> = sqlx::query_as(
                    "UPDATE claims SET status = 'expired', closed_at = ?1, close_reason = '' \
                     WHERE id IN (SELECT id FROM claims WHERE status = 'active' \
                     AND expires_at <= ?1 ORDER BY expires_at LIMIT ?2) \
                     RETURNING id, task_id, task_revision, project_id",
                )
                .bind(&now_text)
                .bind(batch)
                .fetch_all(&mut **tx)
                .await?;

                let mut by_project: BTreeMap<&str, Vec<PendingEvent>> = BTreeMap::new();
                for (claim, task, task_revision, project) in &expired {
                    let claim = parse_uuid("claims.id", claim)?;
                    let task = TaskId::from_uuid(parse_uuid("claims.task_id", task)?);
                    by_project
                        .entry(project)
                        .or_default()
                        .push(PendingEvent::claim(claim, *task_revision, task));
                }
                let stamp = Stamp {
                    actor_id: ActorId::SYSTEM,
                    command_id: CommandId::generate(now),
                    now,
                };
                for (project, events) in by_project {
                    let project = ProjectId::from_uuid(parse_uuid("claims.project_id", project)?);
                    append_events(tx, &project, &stamp, EXPIRE_ACTION, "", events).await?;
                }
                Ok(expired.len())
            })
        })
        .await
    }
}
