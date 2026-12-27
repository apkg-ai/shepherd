use sqlx::{AssertSqlSafe, SqliteConnection};
use uuid::Uuid;

use super::invalid;
use super::references::{Reference, references, wire_field};
use super::staging::pointer;
use crate::error::DomainError;
use crate::model::{Counts, DependencyLevel};
use crate::portability::dag::find_cycle;
use crate::portability::section::Section;
use crate::queries::graph::{dependency_table, scope_parent, scope_rule};
use crate::queries::hierarchy::{CountScope, task_counts_by};
use crate::storage::StorageError;
use crate::storage::rows::parse_uuid;
use crate::workflow::epic::{auto_completable, explicitly_completable};

const PAGE: i64 = 512;

/// Each query yields the old id and member path of its violations, in input order.
const RULES: &[(&str, &str)] = &[
    (
        "SELECT t.id, 'type_key' FROM tasks t \
         WHERE NOT EXISTS (SELECT 1 FROM task_types k WHERE k.key = t.type_key) ORDER BY t.rowid",
        "must name a key in task_types",
    ),
    (
        "SELECT d.id, 'latest_revision_id' FROM documents d \
         WHERE (SELECT COUNT(*) FROM document_revisions r WHERE r.document_id = d.id) \
         != (SELECT MAX(number) FROM document_revisions r WHERE r.document_id = d.id) ORDER BY d.rowid",
        "the document's revisions must be numbered 1..n without gaps",
    ),
    (
        "SELECT d.id, 'latest_revision_id' FROM documents d WHERE d.latest_revision_id IS NOT \
         (SELECT r.id FROM document_revisions r WHERE r.document_id = d.id \
         ORDER BY r.number DESC LIMIT 1) ORDER BY d.rowid",
        "must name the document's highest-numbered revision",
    ),
    (
        "SELECT t.id, 'selected_plan_revision_ids/0' FROM tasks t \
         WHERE t.selected_plan_revision_id IS NOT NULL AND NOT EXISTS (SELECT 1 \
         FROM document_revisions r JOIN documents d ON d.id = r.document_id \
         WHERE r.id = t.selected_plan_revision_id AND d.kind = 'plan' \
         AND d.owner_kind = 'task' AND d.owner_id = t.id) ORDER BY t.rowid",
        "must name a revision of this task's plan document",
    ),
    (
        "SELECT t.id, 'accepted_plan_submission_ids/0' FROM tasks t \
         WHERE t.accepted_plan_submission_id IS NOT NULL AND NOT EXISTS (SELECT 1 \
         FROM submissions s WHERE s.id = t.accepted_plan_submission_id AND s.task_id = t.id \
         AND s.kind = 'plan' AND s.status = 'accepted') ORDER BY t.rowid",
        "must name an accepted plan submission of this task",
    ),
    (
        "SELECT s.id, 'session_id' FROM submissions s JOIN sessions x ON x.id = s.session_id \
         WHERE x.task_id != s.task_id \
         OR x.phase != CASE s.kind WHEN 'plan' THEN 'plan' ELSE 'execute' END ORDER BY s.rowid",
        "must name a session of the same task and phase",
    ),
    (
        "SELECT r.id, 'submission_id' FROM reviews r \
         JOIN submissions s ON s.id = r.submission_id WHERE s.policy = 'none' ORDER BY r.rowid",
        "submissions under review policy none take no review",
    ),
    (
        "SELECT r.id, 'decision' FROM reviews r JOIN submissions s ON s.id = r.submission_id \
         WHERE s.status != CASE r.decision WHEN 'approve' THEN 'accepted' ELSE 'rejected' END ORDER BY r.rowid",
        "must match the reviewed submission's status",
    ),
    // Policies human and agent name the actor kind allowed to review them.
    (
        "SELECT r.id, 'actor_id' FROM reviews r JOIN submissions s ON s.id = r.submission_id \
         JOIN actors a ON a.id = r.actor_id WHERE a.kind != s.policy ORDER BY r.rowid",
        "the reviewer's kind must match the submission's review policy",
    ),
    (
        "SELECT r.id, 'actor_id' FROM reviews r JOIN submissions s ON s.id = r.submission_id \
         WHERE s.policy = 'agent' AND r.actor_id = s.producer_id ORDER BY r.rowid",
        "a producer cannot review its own agent-policy work",
    ),
    (
        "SELECT t.id, 'status' FROM tasks t JOIN epics e ON e.id = t.epic_id \
         WHERE e.status IN ('done', 'cancelled') AND t.status NOT IN ('done', 'cancelled') ORDER BY t.rowid",
        "a done or cancelled epic cannot hold unfinished tasks",
    ),
    // An event's resource names a record of its own type, when it names one.
    (
        "SELECT CAST(e.id AS TEXT), 'resource_id' FROM events e \
         WHERE EXISTS (SELECT 1 FROM id_map m WHERE m.old_id = e.resource_id) AND NOT EXISTS \
         (SELECT 1 FROM id_map m WHERE m.old_id = e.resource_id AND m.kind = CASE e.type \
         WHEN 'project.changed' THEN 'project' WHEN 'goal.changed' THEN 'goals' \
         WHEN 'epic.changed' THEN 'epics' WHEN 'task.changed' THEN 'tasks' \
         WHEN 'dependency.changed' THEN 'dependencies' WHEN 'claim.changed' THEN 'claim' \
         WHEN 'session.recorded' THEN 'sessions' WHEN 'document.changed' THEN 'documents' \
         WHEN 'submission.changed' THEN 'submissions' WHEN 'review.recorded' THEN 'reviews' \
         WHEN 'task_type.changed' THEN 'task_types' END) ORDER BY e.id",
        "must name a record of the event's type",
    ),
    (
        "SELECT CAST(e.id AS TEXT), 'resource_id' FROM events e \
         WHERE e.type = 'project.changed' AND e.resource_id != (SELECT id FROM projects) \
         ORDER BY e.id",
        "must be the exported project's id",
    ),
];

/// Cross-record invariants (plan/13), all before any destination write.
pub(super) async fn run(conn: &mut SqliteConnection) -> Result<(), DomainError> {
    for reference in references() {
        let hit = first(conn, reference_sql(&reference)).await?;
        reject(conn, hit, reference.target.message()).await?;
    }
    for level in [DependencyLevel::Epic, DependencyLevel::Task] {
        let hit = first(conn, scope_sql(level)).await?;
        reject(conn, hit, scope_rule(level).into()).await?;
        acyclic(conn, level).await?;
    }
    for (sql, message) in RULES {
        let hit = first(conn, (*sql).to_string()).await?;
        reject(conn, hit, (*message).to_string()).await?;
    }
    done_epics_completable(conn).await
}

fn reference_sql(reference: &Reference) -> String {
    let (table, column, kind) = (
        reference.table.name(),
        reference.column,
        reference.target.kind_sql(),
    );
    if reference.array {
        format!(
            "SELECT CAST(t.id AS TEXT), '{column}/' || j.key FROM {table} t, json_each(t.{column}) j \
             WHERE NOT EXISTS (SELECT 1 FROM id_map m WHERE m.old_id = j.value AND m.kind = {kind}) \
             ORDER BY t.rowid, j.key"
        )
    } else {
        let field = wire_field(column);
        format!(
            "SELECT CAST(t.id AS TEXT), '{field}' FROM {table} t WHERE t.{column} IS NOT NULL AND NOT EXISTS \
             (SELECT 1 FROM id_map m WHERE m.old_id = t.{column} AND m.kind = {kind}) \
             ORDER BY t.rowid"
        )
    }
}

fn scope_sql(level: DependencyLevel) -> String {
    let table = dependency_table(level);
    let (parent, column) = scope_parent(level);
    format!(
        "SELECT d.id, 'prerequisite_id' FROM {table} d \
         JOIN {parent} a ON a.id = d.dependent_id JOIN {parent} b ON b.id = d.prerequisite_id \
         WHERE a.{column} != b.{column} ORDER BY d.rowid"
    )
}

async fn first(
    conn: &mut SqliteConnection,
    sql: String,
) -> Result<Option<(String, String)>, DomainError> {
    Ok(sqlx::query_as(AssertSqlSafe(format!("{sql} LIMIT 1")))
        .fetch_optional(conn)
        .await
        .map_err(StorageError::from)?)
}

async fn reject(
    conn: &mut SqliteConnection,
    hit: Option<(String, String)>,
    message: String,
) -> Result<(), DomainError> {
    let Some((id, field)) = hit else {
        return Ok(());
    };
    let found: Option<(String, i64)> =
        sqlx::query_as("SELECT kind, idx FROM id_map WHERE old_id = ?1")
            .bind(&id)
            .fetch_optional(conn)
            .await
            .map_err(StorageError::from)?;
    let (kind, idx) = match found {
        Some(found) => found,
        // Record ids are UUIDs; an integer id is a staged event's position.
        None => {
            let Ok(position) = id.parse::<i64>() else {
                return Err(StorageError::Corrupt(format!("unstaged id {id}")).into());
            };
            (Section::Events.name().to_string(), position - 1)
        }
    };
    Err(invalid(pointer(&kind, idx, &field), message))
}

// Edges stay ID pairs: a project's dependency count is unbounded (plan/13).
async fn acyclic(conn: &mut SqliteConnection, level: DependencyLevel) -> Result<(), DomainError> {
    let table = dependency_table(level);
    let mut edges = Vec::new();
    let mut rowids = Vec::new();
    let mut after = 0_i64;
    loop {
        let page: Vec<(i64, String, String)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT rowid, dependent_id, prerequisite_id FROM {table} \
             WHERE rowid > ?1 ORDER BY rowid LIMIT ?2"
        )))
        .bind(after)
        .bind(PAGE)
        .fetch_all(&mut *conn)
        .await
        .map_err(StorageError::from)?;
        let Some(&(last, _, _)) = page.last() else {
            break;
        };
        after = last;
        for (rowid, dependent, prerequisite) in page {
            edges.push((uuid(&dependent)?, uuid(&prerequisite)?));
            rowids.push(rowid);
        }
    }
    let Some(edge) = find_cycle(&edges) else {
        return Ok(());
    };
    let id: String = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT id FROM {table} WHERE rowid = ?1"
    )))
    .bind(rowids[edge])
    .fetch_one(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    reject(
        conn,
        Some((id, "prerequisite_id".into())),
        "dependencies must not form a cycle".into(),
    )
    .await
}

// A done epic got there through one of the two completion rules (plan/04).
async fn done_epics_completable(conn: &mut SqliteConnection) -> Result<(), DomainError> {
    let mut after = 0_i64;
    loop {
        let page: Vec<(i64, String)> = sqlx::query_as(
            "SELECT rowid, id FROM epics WHERE status = 'done' AND rowid > ?1 \
             ORDER BY rowid LIMIT ?2",
        )
        .bind(after)
        .bind(PAGE)
        .fetch_all(&mut *conn)
        .await
        .map_err(StorageError::from)?;
        let Some(&(last, _)) = page.last() else {
            return Ok(());
        };
        after = last;
        let ids = page
            .iter()
            .map(|(_, id)| uuid(id))
            .collect::<Result<Vec<_>, _>>()?;
        let counts = task_counts_by(conn, CountScope::Epic, &ids).await?;
        for (id, (_, text)) in ids.iter().zip(&page) {
            let counts = counts.get(id).copied().unwrap_or(Counts::ZERO);
            if !auto_completable(counts) && !explicitly_completable(counts) {
                return reject(
                    conn,
                    Some((text.clone(), "status".into())),
                    "a done epic needs every task done or waived".into(),
                )
                .await;
            }
        }
    }
}

fn uuid(text: &str) -> Result<Uuid, DomainError> {
    Ok(parse_uuid("staged id", text)?)
}
