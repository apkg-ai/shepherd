//! Runs-last loading (plan/04 FLOW-02): the project's runs-last type keys and,
//! per epic of the batch's runs-last tasks, whether every required task is done.

use std::collections::{HashMap, HashSet};

use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};
use uuid::Uuid;

use super::push_in_list;
use crate::error::DomainError;
use crate::model::ProjectId;
use crate::storage::rows::parse_uuid;

/// Runs-last type keys and per-epic readiness for one snapshot batch.
pub(super) struct RunsLast {
    pub keys: HashSet<String>,
    pub ready_by_epic: HashMap<Uuid, bool>,
}

/// Constant query count: the key query always, the grouped readiness query
/// only when some task of the batch carries a runs-last type.
pub(super) async fn load(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    tasks: impl Iterator<Item = (Uuid, &str)>,
) -> Result<RunsLast, DomainError> {
    let key_rows =
        sqlx::query("SELECT key FROM task_types WHERE project_id = ?1 AND runs_last = 1")
            .bind(project.to_string())
            .fetch_all(&mut *conn)
            .await?;
    let mut keys: HashSet<String> = HashSet::new();
    for row in &key_rows {
        keys.insert(row.try_get("key")?);
    }
    let epics: HashSet<Uuid> = tasks
        .filter(|(_, type_key)| keys.contains(*type_key))
        .map(|(epic_id, _)| epic_id)
        .collect();
    let mut ready_by_epic: HashMap<Uuid, bool> = HashMap::new();
    if !epics.is_empty() {
        // No required task means no row, so unwrap_or(false) keeps the epic not ready.
        let mut builder = QueryBuilder::<Sqlite>::new(
            "SELECT t.epic_id, \
             SUM(CASE WHEN t.status = 'done' THEN 0 ELSE 1 END) AS unfinished \
             FROM tasks t WHERE t.epic_id IN (",
        );
        push_in_list(&mut builder, epics.iter());
        builder.push(
            ") AND t.waiver_actor_id IS NULL AND t.type_key NOT IN \
             (SELECT key FROM task_types WHERE project_id = ",
        );
        builder.push_bind(project.to_string());
        builder.push(" AND runs_last = 1) GROUP BY t.epic_id");
        let rows = builder.build().fetch_all(&mut *conn).await?;
        for row in &rows {
            let epic_id: String = row.try_get("epic_id")?;
            let unfinished: i64 = row.try_get("unfinished")?;
            ready_by_epic.insert(parse_uuid("tasks.epic_id", &epic_id)?, unfinished == 0);
        }
    }
    Ok(RunsLast {
        keys,
        ready_by_epic,
    })
}
