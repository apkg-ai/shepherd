use sqlx::{QueryBuilder, Row, Sqlite};

use crate::error::DomainError;
use crate::model::{ActorId, EpicId, Learning, ProjectId, TaskId};
use crate::storage::rows::{format_ts, parse_ts, parse_uuid};
use crate::storage::{StorageError, Store};

use super::hierarchy::{epic_exists, project_exists};
use super::{Keyset, ListParams, Page, decode_after, effective_limit, encode_cursor, split_page};

fn learnings_filter(project: &ProjectId, epic: &EpicId) -> String {
    format!("project={project}&epic={epic}")
}

pub(crate) fn learning_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<Learning, DomainError> {
    let session_id: String = row.try_get("session_id")?;
    let task_id: String = row.try_get("task_id")?;
    let actor_id: String = row.try_get("actor_id")?;
    let recorded_at: String = row.try_get("recorded_at")?;
    Ok(Learning {
        session_id: parse_uuid("learnings.session_id", &session_id)?,
        task_id: TaskId::from_uuid(parse_uuid("learnings.task_id", &task_id)?),
        actor_id: ActorId::from_uuid(parse_uuid("learnings.actor_id", &actor_id)?),
        recorded_at: parse_ts("learnings.recorded_at", &recorded_at)?,
        body: row.try_get("body")?,
    })
}

impl Store {
    pub async fn list_epic_learnings(
        &self,
        project: &ProjectId,
        epic: &EpicId,
        params: &ListParams,
    ) -> Result<Page<Learning>, DomainError> {
        let limit = effective_limit(params)?;
        let mut tx = self.pool().begin().await.map_err(StorageError::from)?;
        // Route membership before cursor validity (plan/04).
        if !project_exists(&mut tx, project).await? {
            return Err(DomainError::NotFound);
        }
        if !epic_exists(&mut tx, project, epic).await? {
            return Err(DomainError::NotFound);
        }
        let filter = learnings_filter(project, epic);
        let after = decode_after(params, "listEpicLearnings", &filter)?;

        let mut builder = QueryBuilder::<Sqlite>::new(
            "SELECT s.id AS session_id, s.task_id, s.actor_id, s.ended_at AS recorded_at, \
             s.learnings AS body FROM sessions s \
             JOIN submissions sub ON sub.session_id = s.id \
             JOIN tasks t ON t.id = sub.task_id WHERE t.project_id = ",
        );
        builder.push_bind(project.to_string());
        builder.push(" AND t.epic_id = ");
        builder.push_bind(epic.to_string());
        builder.push(" AND sub.kind = 'work' AND sub.status = 'accepted' AND s.learnings <> ''");
        // Learnings list newest first (plan/07), on the session stamp context assembly uses.
        Keyset::descending("s.ended_at", "s.id").push_page(&mut builder, " AND ", &after, limit);

        let rows = builder.build().fetch_all(&mut *tx).await?;
        tx.commit().await.map_err(StorageError::from)?;
        let items = rows
            .iter()
            .map(learning_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(split_page(items, limit, |learning: &Learning| {
            encode_cursor(
                "listEpicLearnings",
                &filter,
                &format_ts(&learning.recorded_at),
                &learning.session_id.to_string(),
            )
        }))
    }
}

#[cfg(test)]
mod tests;
