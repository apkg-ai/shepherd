use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;

use super::*;

/// The epic's memory task (plan/03): inserted with the epic when the project's
/// memory setting is on and the memory type exists unarchived. It bypasses
/// policy::resolve_task_policy, where an agent could not lower
/// planning_required; the epic's own proposal gate covers the task.
pub(super) async fn insert_memory_task(
    conn: &mut SqliteConnection,
    project: ProjectId,
    epic: EpicId,
    settings: &ProjectSettings,
    now: DateTime<Utc>,
    now_text: &str,
    pending: &mut Vec<PendingEvent>,
) -> Result<(), DomainError> {
    if !settings.memory {
        return Ok(());
    }
    let archived: Option<i64> = sqlx::query_scalar(
        "SELECT archived FROM task_types WHERE project_id = ?1 AND key = 'memory'",
    )
    .bind(project.to_string())
    .fetch_optional(&mut *conn)
    .await?;
    if archived != Some(0) {
        return Ok(());
    }
    let task_id = TaskId::generate(now);
    sqlx::query(
        "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, \
         epic_id, title, description, type_key, status, phase, \
         planning_required, plan_review, work_review, archived, attempt_count) \
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, 'memory', 'open', 'execution', \
         0, ?8, 'human', 0, 0)",
    )
    .bind(task_id.to_string())
    .bind(Revision::INITIAL.value())
    .bind(now_text)
    .bind(project.to_string())
    .bind(epic.to_string())
    .bind("Condense this epic's learnings into the project memory")
    .bind(
        "Rewrite the project memory from this epic's accepted learnings. \
         See \"Running a memory task\" in the agent guide.",
    )
    .bind(settings.plan_review.as_str())
    .execute(&mut *conn)
    .await?;
    pending.push(PendingEvent::task(task_id, Revision::INITIAL, epic));
    Ok(())
}
