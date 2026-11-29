use super::*;

#[test]
fn timestamps_format_fixed_width_and_round_trip() {
    let now: DateTime<Utc> = "2026-09-14T00:00:01.020Z".parse().unwrap();
    let text = format_ts(&now);
    assert_eq!(text, "2026-09-14T00:00:01.020Z");
    assert_eq!(text.len(), 24);
    assert_eq!(parse_ts("created_at", &text).unwrap(), now);
}

#[test]
fn fixed_width_timestamps_sort_lexicographically() {
    let earlier = format_ts(&"2026-09-14T00:00:09.999Z".parse().unwrap());
    let later = format_ts(&"2026-09-14T00:00:10.000Z".parse().unwrap());
    assert!(earlier < later);
}

#[test]
fn malformed_stored_values_are_corrupt_errors() {
    assert!(matches!(
        parse_ts("created_at", "2026-02-30T00:00:00Z"),
        Err(StorageError::Corrupt(_))
    ));
    assert!(matches!(
        parse_ts("created_at", "not-a-time"),
        Err(StorageError::Corrupt(_))
    ));
    assert!(matches!(
        parse_uuid("id", "not-a-uuid"),
        Err(StorageError::Corrupt(_))
    ));
    assert!(matches!(
        parse_flag("revoked", 2),
        Err(StorageError::Corrupt(_))
    ));
}

#[test]
fn flags_parse_stored_integers() {
    assert!(!parse_flag("revoked", 0).unwrap());
    assert!(parse_flag("revoked", 1).unwrap());
}

#[test]
fn uuids_round_trip_through_text() {
    let id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    assert_eq!(parse_uuid("id", &id.to_string()).unwrap(), id);
}

use std::sync::Arc;

use crate::model::{Clock, TestClock};
use crate::storage::testing::{store_options, test_clock};
use crate::storage::{Store, open};

async fn test_store(dir: &tempfile::TempDir, clock: Arc<TestClock>) -> Store {
    open(store_options(dir.path(), "shepherd.db", clock))
        .await
        .unwrap()
}

fn test_actor(now: DateTime<Utc>) -> Actor {
    Actor {
        id: ActorId::generate(now),
        kind: ActorKind::Human,
        label: "owner".to_string(),
        revoked: false,
        created_at: now,
    }
}

#[tokio::test]
async fn actors_round_trip_through_their_table() {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = test_store(&dir, clock.clone()).await;
    let actor = test_actor(clock.now());
    let mut conn = store.pool().acquire().await.unwrap();
    insert_actor(&mut conn, &actor).await.unwrap();
    assert_eq!(
        get_actor(store.pool(), &actor.id).await.unwrap(),
        Some(actor.clone())
    );
    let missing = ActorId::generate(clock.now());
    assert_eq!(get_actor(store.pool(), &missing).await.unwrap(), None);
}

#[tokio::test]
async fn idempotency_rows_round_trip_and_expire_with_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = test_store(&dir, clock.clone()).await;
    let actor = test_actor(clock.now());
    let mut conn = store.pool().acquire().await.unwrap();
    insert_actor(&mut conn, &actor).await.unwrap();

    let key = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let record = IdempotencyRecord {
        actor_id: actor.id,
        key,
        command_id: CommandId::generate(clock.now()),
        request_hash: "hash-1".to_string(),
        response_status: 201,
        sealed: SealedResponse {
            ciphertext: vec![1, 2, 3],
            nonce: vec![9; 12],
        },
        created_at: clock.now(),
        expires_at: clock.now() + chrono::TimeDelta::days(7),
    };
    put_idempotency(&mut conn, &record).await.unwrap();

    let found = get_idempotency(store.pool(), &actor.id, &key, clock.now())
        .await
        .unwrap()
        .expect("record within TTL");
    assert_eq!(found.command_id, record.command_id);
    assert_eq!(found.request_hash, "hash-1");
    assert_eq!(found.response_status, 201);
    assert_eq!(found.sealed.ciphertext, vec![1, 2, 3]);
    assert_eq!(found.sealed.nonce, vec![9; 12]);
    assert_eq!(found.expires_at, record.expires_at);

    clock.advance(chrono::TimeDelta::days(7));
    assert!(
        get_idempotency(store.pool(), &actor.id, &key, clock.now())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn expired_idempotency_key_is_reusable_and_live_key_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = test_store(&dir, clock.clone()).await;
    let actor = test_actor(clock.now());
    let mut conn = store.pool().acquire().await.unwrap();
    insert_actor(&mut conn, &actor).await.unwrap();

    let key = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let record = |clock: &TestClock, hash: &str| IdempotencyRecord {
        actor_id: actor.id,
        key,
        command_id: CommandId::generate(clock.now()),
        request_hash: hash.to_string(),
        response_status: 201,
        sealed: SealedResponse {
            ciphertext: vec![1],
            nonce: vec![0; 12],
        },
        created_at: clock.now(),
        expires_at: clock.now() + chrono::TimeDelta::days(7),
    };
    put_idempotency(&mut conn, &record(&clock, "hash-first"))
        .await
        .unwrap();

    let err = put_idempotency(&mut conn, &record(&clock, "hash-second"))
        .await
        .unwrap_err();
    assert!(matches!(err, StorageError::Sqlx(_)));

    clock.advance(chrono::TimeDelta::days(7));
    put_idempotency(&mut conn, &record(&clock, "hash-after-expiry"))
        .await
        .unwrap();
    let found = get_idempotency(store.pool(), &actor.id, &key, clock.now())
        .await
        .unwrap()
        .expect("replacement record");
    assert_eq!(found.request_hash, "hash-after-expiry");
}

#[tokio::test]
async fn idempotency_rows_require_a_registered_actor() {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = test_store(&dir, clock.clone()).await;
    let record = IdempotencyRecord {
        actor_id: ActorId::generate(clock.now()),
        key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        command_id: CommandId::generate(clock.now()),
        request_hash: "hash-1".to_string(),
        response_status: 200,
        sealed: SealedResponse {
            ciphertext: vec![],
            nonce: vec![0; 12],
        },
        created_at: clock.now(),
        expires_at: clock.now() + chrono::TimeDelta::days(7),
    };
    let mut conn = store.pool().acquire().await.unwrap();
    let err = put_idempotency(&mut conn, &record).await.unwrap_err();
    assert!(matches!(err, StorageError::Sqlx(_)));
}
