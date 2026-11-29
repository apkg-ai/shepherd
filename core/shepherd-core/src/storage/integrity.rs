use sqlx::SqliteConnection;

use super::StorageError;

// Enough violations to act on without dumping an unbounded report.
const MAX_REPORTED: usize = 5;

/// `Full` is the offline restore depth; `Quick` keeps daemon startup cheap
/// (plan/13: startup runs quick_check and foreign_key_check).
#[derive(Clone, Copy)]
pub(crate) enum PageCheck {
    Quick,
    Full,
}

/// Page structure plus every declared foreign key, the single check shared by
/// restore verification and daemon startup.
pub(crate) async fn check_database(
    conn: &mut SqliteConnection,
    depth: PageCheck,
) -> Result<(), StorageError> {
    let pragma = match depth {
        PageCheck::Quick => "PRAGMA quick_check",
        PageCheck::Full => "PRAGMA integrity_check",
    };
    let pages: Vec<String> = sqlx::query_scalar(pragma).fetch_all(&mut *conn).await?;
    if pages != ["ok"] {
        let shown: Vec<&str> = pages
            .iter()
            .take(MAX_REPORTED)
            .map(String::as_str)
            .collect();
        return Err(StorageError::Integrity(format!(
            "page check: {}",
            shown.join("; ")
        )));
    }

    let violations: Vec<(String, Option<i64>, String, i64)> =
        sqlx::query_as("PRAGMA foreign_key_check")
            .fetch_all(&mut *conn)
            .await?;
    if !violations.is_empty() {
        let shown: Vec<String> = violations
            .iter()
            .take(MAX_REPORTED)
            .map(|(table, rowid, parent, _)| match rowid {
                Some(rowid) => format!("{table} rowid {rowid} references a missing {parent}"),
                None => format!("{table} references a missing {parent}"),
            })
            .collect();
        return Err(StorageError::Integrity(format!(
            "{} foreign key violation(s): {}",
            violations.len(),
            shown.join("; ")
        )));
    }
    Ok(())
}
