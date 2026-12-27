use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, Row, SqliteConnection};
use uuid::Uuid;

use super::{IMPORT_ACTION, IMPORT_REASON};
use crate::commands::{PendingEvent, Stamp, append_events};
use crate::error::DomainError;
use crate::model::{
    DependencyId, DocumentId, EpicId, GoalId, ProjectId, Revision, TaskId, TaskTypeId,
};
use crate::portability::tables::Table;
use crate::storage::StorageError;
use crate::storage::rows::parse_uuid;

// Rows travel as JSON batches; a page bounds memory to a few records.
const PAGE: i64 = 64;
const EVENT_PAGE: i64 = 512;

/// Copies every staged row into the destination, parents first.
pub(super) async fn copy_rows(
    staged: &mut SqliteConnection,
    tx: &mut SqliteConnection,
) -> Result<(), DomainError> {
    for table in Table::ALL {
        let name = table.name();
        let mut columns: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
                .bind(name)
                .fetch_all(&mut *staged)
                .await
                .map_err(StorageError::from)?;
        // Staged event ids are document positions; the destination renumbers.
        if table == Table::Events {
            columns.retain(|column| column != "id");
        }
        let fields: Vec<String> = columns.iter().map(|c| format!("'{c}', {c}")).collect();
        let values: Vec<String> = columns.iter().map(|c| format!("value ->> '{c}'")).collect();
        // ORDER BY key keeps the destination's fresh ids in staged order.
        let order = if table == Table::Events {
            " ORDER BY key"
        } else {
            ""
        };
        transfer(
            staged,
            tx,
            &format!("json_object({}) FROM {name}", fields.join(", ")),
            &format!(
                "INSERT INTO {name} ({}) SELECT {} FROM json_each(?1){order}",
                columns.join(", "),
                values.join(", ")
            ),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Stores the complete old-to-new map the response and its replays stream.
pub(super) async fn copy_id_map(
    staged: &mut SqliteConnection,
    tx: &mut SqliteConnection,
    project: &ProjectId,
) -> Result<(), DomainError> {
    transfer(
        staged,
        tx,
        "json_object('old', old_id, 'new', new_id) FROM id_map",
        "INSERT INTO import_id_map (project_id, old_id, new_id) \
         SELECT ?2, value ->> 'old', value ->> 'new' FROM json_each(?1)",
        Some(project.to_string()),
    )
    .await
}

// `select` is `<json expr> FROM <table>`; `insert` reads the batch as ?1.
async fn transfer(
    staged: &mut SqliteConnection,
    tx: &mut SqliteConnection,
    select: &str,
    insert: &str,
    project: Option<String>,
) -> Result<(), DomainError> {
    let read = format!("SELECT rowid, {select} WHERE rowid > ?1 ORDER BY rowid LIMIT ?2");
    let mut after = 0_i64;
    loop {
        let page: Vec<(i64, String)> = sqlx::query_as(AssertSqlSafe(read.clone()))
            .bind(after)
            .bind(PAGE)
            .fetch_all(&mut *staged)
            .await
            .map_err(StorageError::from)?;
        let Some(&(last, _)) = page.last() else {
            return Ok(());
        };
        after = last;
        let rows: Vec<String> = page.into_iter().map(|(_, row)| row).collect();
        let mut query =
            sqlx::query(AssertSqlSafe(insert.to_string())).bind(format!("[{}]", rows.join(",")));
        if let Some(project) = &project {
            query = query.bind(project);
        }
        query.execute(&mut *tx).await.map_err(StorageError::from)?;
    }
}

type Build = fn(&SqliteRow) -> Result<PendingEvent, DomainError>;

// One source per resource kind, in event kind-rank order (plan/08).
const EVENTS: &[(&str, Build)] = &[
    ("SELECT id, revision FROM projects", |row| {
        Ok(PendingEvent::project(
            ProjectId::from_uuid(id(row, "id")?),
            revision(row)?,
        ))
    }),
    ("SELECT id, revision FROM goals", |row| {
        Ok(PendingEvent::goal(
            GoalId::from_uuid(id(row, "id")?),
            revision(row)?,
        ))
    }),
    ("SELECT id, revision, goal_id FROM epics", |row| {
        Ok(PendingEvent::epic(
            EpicId::from_uuid(id(row, "id")?),
            revision(row)?,
            GoalId::from_uuid(id(row, "goal_id")?),
        ))
    }),
    ("SELECT id, revision, epic_id FROM tasks", |row| {
        Ok(PendingEvent::task(
            TaskId::from_uuid(id(row, "id")?),
            revision(row)?,
            EpicId::from_uuid(id(row, "epic_id")?),
        ))
    }),
    ("SELECT id, revision FROM task_types", |row| {
        Ok(PendingEvent::task_type(
            TaskTypeId::from_uuid(id(row, "id")?),
            revision(row)?,
        ))
    }),
    (
        "SELECT d.id, d.revision, d.dependent_id, d.prerequisite_id, p.goal_id AS scope \
         FROM epic_dependencies d JOIN epics p ON p.id = d.dependent_id UNION ALL \
         SELECT d.id, d.revision, d.dependent_id, d.prerequisite_id, p.epic_id \
         FROM task_dependencies d JOIN tasks p ON p.id = d.dependent_id",
        |row| {
            Ok(PendingEvent::dependency(
                DependencyId::from_uuid(id(row, "id")?),
                revision(row)?,
                vec![
                    id(row, "dependent_id")?,
                    id(row, "prerequisite_id")?,
                    id(row, "scope")?,
                ],
            ))
        },
    ),
    ("SELECT id, revision, task_id FROM submissions", |row| {
        Ok(PendingEvent::submission(
            id(row, "id")?,
            revision(row)?.value(),
            TaskId::from_uuid(id(row, "task_id")?),
        ))
    }),
    ("SELECT id, task_id FROM sessions", |row| {
        Ok(PendingEvent::session(
            id(row, "id")?,
            TaskId::from_uuid(id(row, "task_id")?),
        ))
    }),
    ("SELECT id, revision, owner_id FROM documents", |row| {
        Ok(PendingEvent::document(
            DocumentId::from_uuid(id(row, "id")?),
            revision(row)?,
            id(row, "owner_id")?,
        ))
    }),
    (
        "SELECT r.id, r.submission_id, s.task_id FROM reviews r \
         JOIN submissions s ON s.id = r.submission_id",
        |row| {
            Ok(PendingEvent::review(
                id(row, "id")?,
                id(row, "submission_id")?,
                TaskId::from_uuid(id(row, "task_id")?),
            ))
        },
    ),
];

/// One `system.import` event per imported resource, ordered by kind then id.
pub(super) async fn append_import_events(
    staged: &mut SqliteConnection,
    tx: &mut SqliteConnection,
    project: &ProjectId,
    stamp: &Stamp,
) -> Result<(), DomainError> {
    for (source, build) in EVENTS {
        let read = format!("SELECT * FROM ({source}) WHERE id > ?1 ORDER BY id LIMIT ?2");
        let mut after = String::new();
        loop {
            let rows = sqlx::query(AssertSqlSafe(read.clone()))
                .bind(&after)
                .bind(EVENT_PAGE)
                .fetch_all(&mut *staged)
                .await
                .map_err(StorageError::from)?;
            let Some(last) = rows.last() else {
                break;
            };
            after = last.try_get("id").map_err(StorageError::from)?;
            let events = rows.iter().map(build).collect::<Result<Vec<_>, _>>()?;
            append_events(tx, project, stamp, IMPORT_ACTION, IMPORT_REASON, events).await?;
        }
    }
    Ok(())
}

fn id(row: &SqliteRow, column: &str) -> Result<Uuid, DomainError> {
    let text: String = row.try_get(column).map_err(StorageError::from)?;
    Ok(parse_uuid(column, &text)?)
}

fn revision(row: &SqliteRow) -> Result<Revision, DomainError> {
    let value: i64 = row.try_get("revision").map_err(StorageError::from)?;
    Revision::from_stored("revision", value)
}
