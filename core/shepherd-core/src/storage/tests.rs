use super::*;
use crate::model::ActorId;

fn codec() -> TestCodec {
    TestCodec::new(Arc::new(TestKeyProvider([7; 32])))
}

fn aad_parts() -> (ActorId, Uuid) {
    let actor = ActorId::generate("2026-09-14T00:00:00Z".parse().unwrap());
    (actor, Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)))
}

#[test]
fn codec_round_trips_sealed_responses() {
    let codec = codec();
    let (actor, key) = aad_parts();
    let aad = IdempotencyAad {
        actor_id: &actor,
        key: &key,
        request_hash: "hash-1",
    };
    let sealed = codec.seal(&aad, b"response body").unwrap();
    assert_ne!(sealed.ciphertext, b"response body");
    assert_eq!(sealed.nonce.len(), 12);
    assert_eq!(codec.open(&aad, &sealed).unwrap(), b"response body");
}

#[test]
fn codec_rejects_wrong_aad_and_tampering() {
    let codec = codec();
    let (actor, key) = aad_parts();
    let aad = IdempotencyAad {
        actor_id: &actor,
        key: &key,
        request_hash: "hash-1",
    };
    let sealed = codec.seal(&aad, b"response body").unwrap();

    let wrong_aad = IdempotencyAad {
        actor_id: &actor,
        key: &key,
        request_hash: "hash-2",
    };
    assert!(matches!(
        codec.open(&wrong_aad, &sealed),
        Err(StorageError::Codec(_))
    ));

    let mut tampered = SealedResponse {
        ciphertext: sealed.ciphertext.clone(),
        nonce: sealed.nonce.clone(),
    };
    tampered.ciphertext[0] ^= 0xff;
    assert!(matches!(
        codec.open(&aad, &tampered),
        Err(StorageError::Codec(_))
    ));

    let short = SealedResponse {
        ciphertext: vec![1, 2, 3],
        nonce: sealed.nonce,
    };
    assert!(matches!(
        codec.open(&aad, &short),
        Err(StorageError::Codec(_))
    ));

    let empty_nonce = SealedResponse {
        ciphertext: vec![0; 16],
        nonce: Vec::new(),
    };
    assert!(matches!(
        codec.open(&aad, &empty_nonce),
        Err(StorageError::Codec(_))
    ));
}

#[tokio::test]
async fn ping_answers_until_the_pool_closes() {
    let dir = tempfile::tempdir().unwrap();
    let options = testing::store_options(dir.path(), "shepherd.db", testing::test_clock());
    let store = open(options).await.unwrap();
    store.ping().await.unwrap();
    store.close().await;
    assert!(matches!(store.ping().await, Err(StorageError::Sqlx(_))));
}
