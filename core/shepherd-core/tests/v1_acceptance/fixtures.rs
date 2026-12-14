use std::sync::Arc;

use chrono::{DateTime, Utc};
use shepherd_core::commands::CommandContext;
use shepherd_core::model::{Actor, ActorId, ActorKind, CommandId, TestClock};
use shepherd_core::storage::rows::insert_actor;
use shepherd_core::storage::{Store, open, testing};
use uuid::Uuid;

pub async fn open_store(dir: &tempfile::TempDir, clock: Arc<TestClock>) -> Store {
    open(testing::store_options(dir.path(), "shepherd.db", clock))
        .await
        .unwrap()
}

pub async fn register(store: &Store, now: DateTime<Utc>, kind: ActorKind, label: &str) -> Actor {
    let actor = Actor {
        id: ActorId::generate(now),
        kind,
        label: label.to_string(),
        revoked: false,
        created_at: now,
    };
    let inserted = actor.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &inserted).await }))
        .await
        .unwrap();
    actor
}

/// A fresh command: new id and idempotency key, and a request hash unique to
/// the call so a replay is the only way to match it.
pub fn ctx(actor: &Actor, now: DateTime<Utc>, expected_revision: Option<i64>) -> CommandContext {
    let key = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(now),
        idempotency_key: key,
        request_hash: Some(format!("request-{key}")),
        expected_revision,
    }
}

pub type Snapshot = Vec<(String, Vec<String>)>;

pub async fn snapshot(store: &Store) -> Snapshot {
    let mut conn = store.pool().acquire().await.unwrap();
    testing::table_contents(&mut conn).await
}
