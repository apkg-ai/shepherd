use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::sqlite::SqliteRow;
use sqlx::{Executor, Row, Sqlite, SqliteConnection};
use uuid::Uuid;

use super::{SealedResponse, StorageError};
use crate::model::{Actor, ActorId, ActorKind, CommandId};

pub fn format_ts(value: &DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn parse_ts(column: &str, value: &str) -> Result<DateTime<Utc>, StorageError> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|err| StorageError::Corrupt(format!("{column}: {value:?}: {err}")))
}

pub fn parse_uuid(column: &str, value: &str) -> Result<Uuid, StorageError> {
    Uuid::parse_str(value)
        .map_err(|err| StorageError::Corrupt(format!("{column}: {value:?}: {err}")))
}

pub fn parse_flag(column: &str, value: i64) -> Result<bool, StorageError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(StorageError::Corrupt(format!("{column}: {other}"))),
    }
}

pub struct SchemaMetaRow {
    pub version: i64,
    pub export_version: String,
}

pub async fn read_schema_meta<'e, E>(executor: E) -> Result<SchemaMetaRow, StorageError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query("SELECT version, export_version FROM schema_meta")
        .fetch_one(executor)
        .await?;
    Ok(SchemaMetaRow {
        version: row.try_get("version")?,
        export_version: row.try_get("export_version")?,
    })
}

// Write helpers take the caller's transaction (plan/05); reads stay generic.
pub async fn insert_actor(conn: &mut SqliteConnection, actor: &Actor) -> Result<(), StorageError> {
    sqlx::query(
        "INSERT INTO actors (id, kind, label, revoked, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(actor.id.to_string())
    .bind(actor.kind.as_str())
    .bind(&actor.label)
    .bind(i64::from(actor.revoked))
    .bind(format_ts(&actor.created_at))
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn get_actor<'e, E>(executor: E, id: &ActorId) -> Result<Option<Actor>, StorageError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query("SELECT id, kind, label, revoked, created_at FROM actors WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(executor)
        .await?
        .map(actor_from_row)
        .transpose()
}

pub(crate) fn actor_from_row(row: SqliteRow) -> Result<Actor, StorageError> {
    let id: String = row.try_get("id")?;
    let kind: String = row.try_get("kind")?;
    let created_at: String = row.try_get("created_at")?;
    Ok(Actor {
        id: ActorId::from_uuid(parse_uuid("actors.id", &id)?),
        kind: ActorKind::parse(&kind)
            .ok_or_else(|| StorageError::Corrupt(format!("actors.kind: {kind:?}")))?,
        label: row.try_get("label")?,
        revoked: parse_flag("actors.revoked", row.try_get("revoked")?)?,
        created_at: parse_ts("actors.created_at", &created_at)?,
    })
}

pub struct IdempotencyRecord {
    pub actor_id: ActorId,
    pub key: Uuid,
    pub command_id: CommandId,
    pub request_hash: String,
    pub response_status: i64,
    pub sealed: SealedResponse,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// Expired replay records each write removes besides its own key.
pub const IDEMPOTENCY_PRUNE_BATCH: i64 = 64;

pub async fn put_idempotency(
    conn: &mut SqliteConnection,
    record: &IdempotencyRecord,
) -> Result<(), StorageError> {
    // Bounded so no single command pays for a long idle backlog.
    sqlx::query(
        "DELETE FROM idempotency WHERE rowid IN \
         (SELECT rowid FROM idempotency WHERE expires_at <= ?1 LIMIT ?2)",
    )
    .bind(format_ts(&record.created_at))
    .bind(IDEMPOTENCY_PRUNE_BATCH)
    .execute(&mut *conn)
    .await?;
    // An expired key must stay reusable; live-key conflict semantics arrive in step 010.
    sqlx::query("DELETE FROM idempotency WHERE actor_id = ?1 AND key = ?2 AND expires_at <= ?3")
        .bind(record.actor_id.to_string())
        .bind(record.key.to_string())
        .bind(format_ts(&record.created_at))
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO idempotency (actor_id, key, command_id, request_hash, response_status, \
         response_ciphertext, nonce, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(record.actor_id.to_string())
    .bind(record.key.to_string())
    .bind(record.command_id.to_string())
    .bind(&record.request_hash)
    .bind(record.response_status)
    .bind(&record.sealed.ciphertext)
    .bind(&record.sealed.nonce)
    .bind(format_ts(&record.created_at))
    .bind(format_ts(&record.expires_at))
    .execute(conn)
    .await?;
    Ok(())
}

// Fixed-width RFC 3339 keeps the TEXT expires_at comparison correct.
pub async fn get_idempotency<'e, E>(
    executor: E,
    actor_id: &ActorId,
    key: &Uuid,
    now: DateTime<Utc>,
) -> Result<Option<IdempotencyRecord>, StorageError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "SELECT actor_id, key, command_id, request_hash, response_status, \
         response_ciphertext, nonce, created_at, expires_at \
         FROM idempotency WHERE actor_id = ?1 AND key = ?2 AND expires_at > ?3",
    )
    .bind(actor_id.to_string())
    .bind(key.to_string())
    .bind(format_ts(&now))
    .fetch_optional(executor)
    .await?
    .map(idempotency_from_row)
    .transpose()
}

fn idempotency_from_row(row: SqliteRow) -> Result<IdempotencyRecord, StorageError> {
    let actor_id: String = row.try_get("actor_id")?;
    let key: String = row.try_get("key")?;
    let command_id: String = row.try_get("command_id")?;
    let created_at: String = row.try_get("created_at")?;
    let expires_at: String = row.try_get("expires_at")?;
    Ok(IdempotencyRecord {
        actor_id: ActorId::from_uuid(parse_uuid("idempotency.actor_id", &actor_id)?),
        key: parse_uuid("idempotency.key", &key)?,
        command_id: CommandId::from_uuid(parse_uuid("idempotency.command_id", &command_id)?),
        request_hash: row.try_get("request_hash")?,
        response_status: row.try_get("response_status")?,
        sealed: SealedResponse {
            ciphertext: row.try_get("response_ciphertext")?,
            nonce: row.try_get("nonce")?,
        },
        created_at: parse_ts("idempotency.created_at", &created_at)?,
        expires_at: parse_ts("idempotency.expires_at", &expires_at)?,
    })
}

#[cfg(test)]
mod tests;
