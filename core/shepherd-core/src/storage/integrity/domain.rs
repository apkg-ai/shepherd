use sqlx::SqliteConnection;

use super::{IntegrityIssue, RESTORE};
use crate::portability::dag::find_cycle;
use crate::storage::StorageError;

/// The baseline migration creates these and later ones never drop them, so
/// even a database still awaiting migrations holds every one.
const BASELINE_TABLES: [&str; 21] = [
    "actors",
    "browser_sessions",
    "claims",
    "command_lock",
    "credentials",
    "document_revisions",
    "documents",
    "epic_dependencies",
    "epics",
    "events",
    "goals",
    "idempotency",
    "projects",
    "reviews",
    "schema_meta",
    "security_audit",
    "sessions",
    "submissions",
    "task_dependencies",
    "task_types",
    "tasks",
];

/// Invariants every command relies on that no SQL constraint expresses.
/// Each one is enforced by the commands, so a finding means damage.
pub(super) async fn issues(
    conn: &mut SqliteConnection,
) -> Result<Vec<IntegrityIssue>, StorageError> {
    let present: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table'")
            .fetch_all(&mut *conn)
            .await?;
    let has = |table: &str| present.iter().any(|name| name == table);
    let mut issues: Vec<IntegrityIssue> = BASELINE_TABLES
        .into_iter()
        .filter(|table| !has(table))
        .map(|table| {
            issue(
                "missing_table",
                Some(table),
                None,
                "is absent; every v1 database has it".into(),
            )
        })
        .collect();
    if has("command_lock") {
        let lock_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM command_lock WHERE id = 1")
            .fetch_one(&mut *conn)
            .await?;
        if lock_rows != 1 {
            issues.push(issue(
                "command_lock",
                None,
                None,
                "the write-serialization row is missing, so every command fails".into(),
            ));
        }
    }
    if has("schema_meta") {
        let meta_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM schema_meta")
            .fetch_one(&mut *conn)
            .await?;
        if meta_rows != 1 {
            issues.push(issue(
                "schema_meta",
                None,
                None,
                format!("holds {meta_rows} rows; exactly one names the schema version"),
            ));
        }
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
        if !has(table) {
            continue;
        }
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
                Some(table),
                Some(id),
                format!("{dependent} -> {prerequisite} lies on a dependency cycle"),
            ));
        }
    }
    Ok(issues)
}

fn issue(
    check: &'static str,
    table: Option<&str>,
    id: Option<&str>,
    detail: String,
) -> IntegrityIssue {
    IntegrityIssue {
        check,
        table: table.map(str::to_string),
        id: id.map(str::to_string),
        detail,
        action: RESTORE,
    }
}
