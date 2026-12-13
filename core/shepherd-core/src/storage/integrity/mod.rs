mod domain;
mod key;

use serde::Serialize;
use sqlx::SqliteConnection;

use super::StorageError;

pub(crate) use key::replay_key_issue;

// Page and foreign-key checks list at most 100 findings each: enough to act
// on without an unbounded report. A startup failure names the first few.
const SUMMARIZED: usize = 5;
pub(crate) const RESTORE: &str = "restore a backup with `shepherd-server restore --from <dir>`";

/// One integrity finding, naming the resource when the check can.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntegrityIssue {
    pub check: &'static str,
    pub table: Option<String>,
    pub id: Option<String>,
    pub detail: String,
    pub action: &'static str,
}

impl IntegrityIssue {
    pub fn render(&self) -> String {
        let place = match (&self.table, &self.id) {
            (Some(table), Some(id)) => format!(" {table} {id}"),
            (Some(table), None) => format!(" {table}"),
            _ => String::new(),
        };
        format!("{}:{place} {}", self.check.replace('_', " "), self.detail)
    }
}

/// `Full` is the offline depth (restore, doctor); `Quick` keeps daemon
/// startup cheap (plan/13: startup runs quick_check and foreign_key_check).
#[derive(Clone, Copy)]
pub enum PageCheck {
    Quick,
    Full,
}

/// Page structure, every declared foreign key, then the domain invariants no
/// constraint can express. A damaged page stops there: later checks would
/// read through it.
pub(crate) async fn inspect(
    conn: &mut SqliteConnection,
    depth: PageCheck,
) -> Result<Vec<IntegrityIssue>, StorageError> {
    let pages = page_issues(conn, depth).await?;
    if !pages.is_empty() {
        return Ok(pages);
    }
    let mut issues = foreign_key_issues(conn).await?;
    issues.extend(domain::issues(conn).await?);
    Ok(issues)
}

/// The single check shared by restore verification and daemon startup.
pub(crate) async fn check_database(
    conn: &mut SqliteConnection,
    depth: PageCheck,
) -> Result<(), StorageError> {
    let issues = inspect(conn, depth).await?;
    if issues.is_empty() {
        return Ok(());
    }
    Err(StorageError::Integrity(summarize(&issues)))
}

pub(crate) fn summarize(issues: &[IntegrityIssue]) -> String {
    let shown: Vec<String> = issues
        .iter()
        .take(SUMMARIZED)
        .map(IntegrityIssue::render)
        .collect();
    let more = if issues.len() > SUMMARIZED {
        "; run `shepherd-server doctor` for the rest"
    } else {
        ""
    };
    format!(
        "{} integrity issue(s): {}{more}",
        issues.len(),
        shown.join("; ")
    )
}

async fn page_issues(
    conn: &mut SqliteConnection,
    depth: PageCheck,
) -> Result<Vec<IntegrityIssue>, StorageError> {
    let pragma = match depth {
        PageCheck::Quick => "PRAGMA quick_check(100)",
        PageCheck::Full => "PRAGMA integrity_check(100)",
    };
    let pages: Vec<String> = sqlx::query_scalar(pragma).fetch_all(&mut *conn).await?;
    if pages == ["ok"] {
        return Ok(Vec::new());
    }
    Ok(pages
        .into_iter()
        .map(|detail| IntegrityIssue {
            check: "page_check",
            table: None,
            id: None,
            detail,
            action: RESTORE,
        })
        .collect())
}

async fn foreign_key_issues(
    conn: &mut SqliteConnection,
) -> Result<Vec<IntegrityIssue>, StorageError> {
    // One pass: the window count reports the total beyond the listed rows.
    let violations: Vec<(String, Option<i64>, String, String, i64)> = sqlx::query_as(
        "SELECT fk.\"table\", fk.\"rowid\", fk.parent, \
         (SELECT group_concat(\"from\", ', ') FROM pragma_foreign_key_list(fk.\"table\") \
          WHERE id = fk.fkid), \
         count(*) OVER () FROM pragma_foreign_key_check AS fk LIMIT 100",
    )
    .fetch_all(&mut *conn)
    .await?;
    let total = violations.first().map_or(0, |row| row.4);
    let mut issues = Vec::with_capacity(violations.len());
    for (table, rowid, parent, columns, _) in violations {
        let id = match rowid {
            Some(rowid) => Some(resource_id(conn, &table, rowid).await?),
            None => None,
        };
        issues.push(IntegrityIssue {
            check: "foreign_key",
            table: Some(table),
            id,
            detail: format!("{columns} references a missing {parent} row"),
            action: RESTORE,
        });
    }
    if total > issues.len() as i64 {
        issues.push(IntegrityIssue {
            check: "foreign_key",
            table: None,
            id: None,
            detail: format!(
                "{} more violation(s) not listed",
                total - issues.len() as i64
            ),
            action: RESTORE,
        });
    }
    Ok(issues)
}

/// The row's own id where the table has one, else its rowid. Only names
/// from this fixed list reach SQL, so the database cannot inject a query.
async fn resource_id(
    conn: &mut SqliteConnection,
    table: &str,
    rowid: i64,
) -> Result<String, StorageError> {
    let query = match table {
        "actors" => "SELECT id FROM actors WHERE rowid = ?1",
        "projects" => "SELECT id FROM projects WHERE rowid = ?1",
        "goals" => "SELECT id FROM goals WHERE rowid = ?1",
        "epics" => "SELECT id FROM epics WHERE rowid = ?1",
        "task_types" => "SELECT id FROM task_types WHERE rowid = ?1",
        "tasks" => "SELECT id FROM tasks WHERE rowid = ?1",
        "documents" => "SELECT id FROM documents WHERE rowid = ?1",
        "document_revisions" => "SELECT id FROM document_revisions WHERE rowid = ?1",
        "claims" => "SELECT id FROM claims WHERE rowid = ?1",
        "sessions" => "SELECT id FROM sessions WHERE rowid = ?1",
        "submissions" => "SELECT id FROM submissions WHERE rowid = ?1",
        "reviews" => "SELECT id FROM reviews WHERE rowid = ?1",
        "epic_dependencies" => "SELECT id FROM epic_dependencies WHERE rowid = ?1",
        "task_dependencies" => "SELECT id FROM task_dependencies WHERE rowid = ?1",
        "credentials" => "SELECT id FROM credentials WHERE rowid = ?1",
        "browser_sessions" => "SELECT id FROM browser_sessions WHERE rowid = ?1",
        // events and security_audit ids are their rowids.
        "events" | "security_audit" => return Ok(rowid.to_string()),
        _ => return Ok(format!("rowid {rowid}")),
    };
    let id: Option<String> = sqlx::query_scalar(query)
        .bind(rowid)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(id.unwrap_or_else(|| format!("rowid {rowid}")))
}

#[cfg(test)]
mod tests;
