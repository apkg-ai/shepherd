use chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, SqliteConnection};

use super::IMPORT_REASON;
use super::references::id_columns;
use crate::error::DomainError;
use crate::model::new_v7;
use crate::portability::tables::Table;
use crate::storage::StorageError;
use crate::storage::rows::format_ts;

const PAGE: i64 = 512;

/// Mints fresh ids, rewrites every id column, then resets what plan/13 does
/// not carry over: live identities and pending reviews.
pub(super) async fn run(
    conn: &mut SqliteConnection,
    now: DateTime<Utc>,
) -> Result<(), DomainError> {
    register_event_ids(conn).await?;
    mint(conn, now).await?;
    for (table, column, array) in id_columns() {
        // The memory CHECK compares owner_id with project_id after each
        // statement, so the pair remaps in one UPDATE.
        if table == Table::Documents && column == "owner_id" {
            continue;
        }
        let name = table.name();
        let sql = if table == Table::Documents && column == "project_id" {
            format!(
                "UPDATE {name} SET project_id = \
                 (SELECT new_id FROM id_map WHERE old_id = project_id), owner_id = \
                 (SELECT new_id FROM id_map WHERE old_id = owner_id)"
            )
        } else if array {
            format!(
                "UPDATE {name} SET {column} = (SELECT json_group_array(m.new_id ORDER BY j.key) \
                 FROM json_each({name}.{column}) j JOIN id_map m ON m.old_id = j.value)"
            )
        } else {
            format!(
                "UPDATE {name} SET {column} = \
                 (SELECT new_id FROM id_map WHERE old_id = {name}.{column}) \
                 WHERE {column} IS NOT NULL"
            )
        };
        execute(conn, sql).await?;
    }
    normalize(conn, &format_ts(&now)).await
}

// Event UUIDs no record carries get one fresh id each, minted in document
// order; registering first keeps the array remap from dropping unknown ids.
async fn register_event_ids(conn: &mut SqliteConnection) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO id_map (old_id, kind, idx) \
         SELECT old_id, 'event', MIN(event_id) - 1 FROM ( \
         SELECT resource_id AS old_id, id AS event_id, 0 AS pos FROM events \
         UNION ALL SELECT command_id, id, 1 FROM events \
         UNION ALL SELECT j.value, e.id, 2 + j.key FROM events e, json_each(e.affected_ids) j \
         ) WHERE true GROUP BY old_id ORDER BY MIN(event_id), MIN(pos) \
         ON CONFLICT DO NOTHING",
    )
    .execute(conn)
    .await
    .map_err(StorageError::from)?;
    Ok(())
}

// Input order: new ids sort, and their events land, as the records arrived.
async fn mint(conn: &mut SqliteConnection, now: DateTime<Utc>) -> Result<(), DomainError> {
    let mut after = 0_i64;
    loop {
        let page: Vec<i64> =
            sqlx::query_scalar("SELECT rowid FROM id_map WHERE rowid > ?1 ORDER BY rowid LIMIT ?2")
                .bind(after)
                .bind(PAGE)
                .fetch_all(&mut *conn)
                .await
                .map_err(StorageError::from)?;
        let Some(&last) = page.last() else {
            return Ok(());
        };
        after = last;
        for rowid in page {
            sqlx::query("UPDATE id_map SET new_id = ?1 WHERE rowid = ?2")
                .bind(new_v7(now).to_string())
                .bind(rowid)
                .execute(&mut *conn)
                .await
                .map_err(StorageError::from)?;
        }
    }
}

async fn normalize(conn: &mut SqliteConnection, now: &str) -> Result<(), DomainError> {
    sqlx::query("UPDATE actors SET revoked = 1, created_at = ?1")
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(StorageError::from)?;
    sqlx::query(
        "UPDATE submissions SET status = 'withdrawn', withdraw_reason = ?2, \
         revision = revision + 1, updated_at = ?1 WHERE status = 'pending'",
    )
    .bind(now)
    .bind(IMPORT_REASON)
    .execute(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    sqlx::query(
        "UPDATE tasks SET phase = CASE phase WHEN 'plan_review' THEN 'planning' \
         ELSE 'execution' END, revision = revision + 1, updated_at = ?1 \
         WHERE phase IN ('plan_review', 'work_review')",
    )
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    Ok(())
}

async fn execute(conn: &mut SqliteConnection, sql: String) -> Result<(), DomainError> {
    sqlx::query(AssertSqlSafe(sql))
        .execute(conn)
        .await
        .map_err(StorageError::from)?;
    Ok(())
}
