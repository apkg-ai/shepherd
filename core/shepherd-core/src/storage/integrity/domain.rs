use sqlx::SqliteConnection;

use super::{IntegrityIssue, RESTORE};
use crate::portability::dag::find_cycle;
use crate::storage::StorageError;

/// Invariants every command relies on that no SQL constraint expresses.
/// Each one is enforced by the commands, so a finding means damage.
pub(super) async fn issues(
    conn: &mut SqliteConnection,
) -> Result<Vec<IntegrityIssue>, StorageError> {
    let mut issues = Vec::new();
    let lock_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM command_lock WHERE id = 1")
        .fetch_one(&mut *conn)
        .await?;
    if lock_rows != 1 {
        issues.push(issue(
            "command_lock",
            None,
            "the write-serialization row is missing, so every command fails".into(),
        ));
    }
    let meta_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM schema_meta")
        .fetch_one(&mut *conn)
        .await?;
    if meta_rows != 1 {
        issues.push(issue(
            "schema_meta",
            None,
            format!("holds {meta_rows} rows; exactly one names the schema version"),
        ));
    }
    for (table, query) in [
        (
            "task_dependencies",
            "SELECT id, dependent_id, prerequisite_id FROM task_dependencies ORDER BY id",
        ),
        (
            "epic_dependencies",
            "SELECT id, dependent_id, prerequisite_id FROM epic_dependencies ORDER BY id",
        ),
    ] {
        let rows: Vec<(String, String, String)> =
            sqlx::query_as(query).fetch_all(&mut *conn).await?;
        let edges: Vec<(&str, &str)> = rows
            .iter()
            .map(|(_, dependent, prerequisite)| (dependent.as_str(), prerequisite.as_str()))
            .collect();
        if let Some(index) = find_cycle(&edges) {
            let (id, dependent, prerequisite) = &rows[index];
            issues.push(issue(
                "dependency_cycle",
                Some((table, id)),
                format!("{dependent} -> {prerequisite} lies on a dependency cycle"),
            ));
        }
    }
    Ok(issues)
}

fn issue(check: &'static str, resource: Option<(&str, &str)>, detail: String) -> IntegrityIssue {
    IntegrityIssue {
        check,
        table: resource.map(|(table, _)| table.to_string()),
        id: resource.map(|(_, id)| id.to_string()),
        detail,
        action: RESTORE,
    }
}
