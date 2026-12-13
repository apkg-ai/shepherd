use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{IntegrityIssue, RESTORE};
use crate::model::ActorId;
use crate::storage::{IdempotencyAad, IdempotencyCodec, SealedResponse, StorageError};

// rowid, actor_id, key, request_hash, ciphertext, nonce
type StoredReply = (i64, String, String, String, Vec<u8>, Vec<u8>);

/// plan/12: the replay key must open what this database sealed. The newest
/// stored reply and browser session are the samples; any one opening proves
/// the key, and a database with neither has nothing to prove.
pub(crate) async fn replay_key_issue(
    conn: &mut SqliteConnection,
    codec: &dyn IdempotencyCodec,
) -> Result<Option<IntegrityIssue>, StorageError> {
    let mut sampled = false;
    let reply: Option<StoredReply> = sqlx::query_as(
        "SELECT rowid, actor_id, key, request_hash, response_ciphertext, nonce FROM idempotency \
         ORDER BY expires_at DESC LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((rowid, actor, key, request_hash, ciphertext, nonce)) = reply {
        sampled = true;
        let (Ok(actor_id), Ok(key)) = (actor.parse::<ActorId>(), key.parse::<Uuid>()) else {
            // No key opens a reply whose AAD cannot be rebuilt: the row is damaged.
            return Ok(Some(IntegrityIssue {
                check: "stored_reply",
                table: Some("idempotency".into()),
                id: Some(format!("rowid {rowid}")),
                detail: "names an actor or key that is not a UUID".into(),
                action: RESTORE,
            }));
        };
        let aad = IdempotencyAad {
            actor_id: &actor_id,
            key: &key,
            request_hash: &request_hash,
        };
        if codec
            .open(&aad, &SealedResponse { ciphertext, nonce })
            .is_ok()
        {
            return Ok(None);
        }
    }
    let session: Option<(String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT id, csrf_ciphertext, csrf_nonce FROM browser_sessions \
         ORDER BY expires_at DESC LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((id, ciphertext, nonce)) = session {
        sampled = true;
        let sealed = SealedResponse { ciphertext, nonce };
        if codec.open_bytes(id.as_bytes(), &sealed).is_ok() {
            return Ok(None);
        }
    }
    Ok(sampled.then(|| IntegrityIssue {
        check: "replay_key",
        table: None,
        id: None,
        detail: "cannot decrypt the replies and sessions this database stored".into(),
        action: "restore the replay-key that belongs to this database from its backup",
    }))
}
