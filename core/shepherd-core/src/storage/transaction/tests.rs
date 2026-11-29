use super::*;
use crate::model::{Actor, ActorId, ActorKind};
use crate::storage::IdempotencyAad;
use crate::storage::open;
use crate::storage::rows::{get_actor, insert_actor};
use crate::storage::testing::{store_options, test_clock};

async fn test_store(dir: &tempfile::TempDir) -> Store {
    open(store_options(dir.path(), "shepherd.db", test_clock()))
        .await
        .unwrap()
}

fn actor(store: &Store, label: &str) -> Actor {
    let now = store.clock().now();
    Actor {
        id: ActorId::generate(now),
        kind: ActorKind::Agent,
        label: label.to_string(),
        revoked: false,
        created_at: now,
    }
}

#[tokio::test]
async fn committed_transaction_persists_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = test_store(&dir).await;
    let actor = actor(&store, "worker");
    let inserted = actor.clone();
    store
        .command_transaction(|tx| {
            Box::pin(async move {
                insert_actor(tx, &inserted).await?;
                Ok(())
            })
        })
        .await
        .unwrap();
    assert_eq!(
        get_actor(store.pool(), &actor.id).await.unwrap(),
        Some(actor)
    );
}

#[tokio::test]
async fn failing_transaction_rolls_back_all_writes() {
    let dir = tempfile::tempdir().unwrap();
    let store = test_store(&dir).await;
    let actor = actor(&store, "worker");
    let inserted = actor.clone();
    let err = store
        .command_transaction(|tx| {
            Box::pin(async move {
                insert_actor(tx, &inserted).await?;
                Err::<(), _>(StorageError::Corrupt("injected failure".into()))
            })
        })
        .await
        .unwrap_err();
    assert!(matches!(err, StorageError::Corrupt(_)));
    assert_eq!(get_actor(store.pool(), &actor.id).await.unwrap(), None);
}

#[test]
fn gcm_codec_round_trips_and_rejects_foreign_actor_aad() {
    let dir = tempfile::tempdir().unwrap();
    let provider =
        Arc::new(FileReplayKeyProvider::provision(&dir.path().join("replay-key")).unwrap());
    let codec = AesGcmCodec::new(provider);
    let now = "2026-09-14T00:00:00Z".parse().unwrap();
    let key = uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let owner = ActorId::generate(now);
    let aad = IdempotencyAad {
        actor_id: &owner,
        key: &key,
        request_hash: "hash-1",
    };
    let sealed = codec.seal(&aad, b"claim grant").unwrap();
    assert_ne!(sealed.ciphertext, b"claim grant");
    assert_eq!(sealed.nonce.len(), 12);
    assert_eq!(codec.open(&aad, &sealed).unwrap(), b"claim grant");

    let other = ActorId::generate(now);
    let foreign = IdempotencyAad {
        actor_id: &other,
        key: &key,
        request_hash: "hash-1",
    };
    assert!(matches!(
        codec.open(&foreign, &sealed),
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

    let bad_nonce = SealedResponse {
        ciphertext: sealed.ciphertext,
        nonce: vec![0; 4],
    };
    assert!(matches!(
        codec.open(&aad, &bad_nonce),
        Err(StorageError::Codec(_))
    ));
}

#[test]
fn replay_key_files_have_0600_and_dir_0700() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secrets").join("replay-key");
    let provisioned = FileReplayKeyProvider::provision(&path).unwrap();
    let file_mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(file_mode, 0o600);
    let dir_mode = fs::metadata(path.parent().unwrap())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700);
    let loaded = FileReplayKeyProvider::load(&path).unwrap();
    assert_eq!(loaded.key(), provisioned.key());
}

#[test]
fn world_readable_replay_key_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("replay-key");
    FileReplayKeyProvider::provision(&path).unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(
        FileReplayKeyProvider::load(&path),
        Err(StorageError::CredentialFile(_))
    ));
}

#[test]
fn wrong_size_replay_key_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("replay-key");
    write_secret_file(&path, b"short").unwrap();
    assert!(matches!(
        FileReplayKeyProvider::load(&path),
        Err(StorageError::CredentialFile(_))
    ));
}

#[test]
fn write_secret_file_replaces_content_and_restores_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("owner-token");
    write_secret_file(&path, b"first").unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
    write_secret_file(&path, b"second").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"second");
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn write_secret_file_replaces_a_symlinked_target_without_following_it() {
    let dir = tempfile::tempdir().unwrap();
    let victim = dir.path().join("victim");
    fs::write(&victim, b"do not touch").unwrap();
    let path = dir.path().join("owner-token");
    std::os::unix::fs::symlink(&victim, &path).unwrap();
    write_secret_file(&path, b"new-secret").unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"do not touch");
    assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
    assert_eq!(fs::read(&path).unwrap(), b"new-secret");
}

#[test]
fn write_secret_file_leaves_no_staging_file_behind() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("replay-key");
    write_secret_file(&path, b"material").unwrap();
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, vec!["replay-key".to_string()]);
}

#[test]
fn second_daemon_is_refused_by_advisory_lock() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.lock");
    let held = DaemonLock::acquire(&path).unwrap();
    assert!(matches!(
        DaemonLock::acquire(&path),
        Err(StorageError::DaemonLocked { .. })
    ));
    drop(held);
    DaemonLock::acquire(&path).unwrap();
}

#[tokio::test]
async fn missing_command_lock_row_fails_loudly() {
    let dir = tempfile::tempdir().unwrap();
    let store = test_store(&dir).await;
    sqlx::query("DELETE FROM command_lock")
        .execute(store.pool())
        .await
        .unwrap();
    let err = store
        .command_transaction(|_tx| Box::pin(async move { Ok(()) }))
        .await
        .unwrap_err();
    assert!(matches!(err, StorageError::Corrupt(_)));
}
