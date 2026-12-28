use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::super::{StorageError, Store};
use crate::error::DomainError;
use crate::model::{Actor, ActorId, ActorKind};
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

struct Holder {
    inside: oneshot::Receiver<()>,
    release: oneshot::Sender<()>,
    task: JoinHandle<Result<(), StorageError>>,
}

fn spawn_holder(store: &Arc<Store>) -> Holder {
    let (inside_tx, inside) = oneshot::channel();
    let (release, release_rx) = oneshot::channel();
    let store = Arc::clone(store);
    let task = tokio::spawn(async move {
        store
            .command_transaction(move |_tx| {
                Box::pin(async move {
                    inside_tx.send(()).unwrap();
                    release_rx.await.unwrap();
                    Ok(())
                })
            })
            .await
    });
    Holder {
        inside,
        release,
        task,
    }
}

#[tokio::test]
async fn queued_commands_take_the_write_turn_in_arrival_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(test_store(&dir).await);
    let holder = spawn_holder(&store);
    holder.inside.await.unwrap();

    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut waiters = Vec::new();
    for i in 0..5usize {
        let store = Arc::clone(&store);
        let order = Arc::clone(&order);
        waiters.push(tokio::spawn(async move {
            store
                .command_transaction(move |_tx| {
                    Box::pin(async move {
                        order.lock().unwrap().push(i);
                        Ok(())
                    })
                })
                .await
        }));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    holder.release.send(()).unwrap();
    holder.task.await.unwrap().unwrap();
    for waiter in waiters {
        waiter.await.unwrap().unwrap();
    }
    assert_eq!(*order.lock().unwrap(), [0, 1, 2, 3, 4]);
}

#[tokio::test]
async fn queued_commands_hold_no_connection() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(test_store(&dir).await);
    let holder = spawn_holder(&store);
    holder.inside.await.unwrap();

    let mut waiters = Vec::new();
    for _ in 0..9 {
        let store = Arc::clone(&store);
        waiters.push(tokio::spawn(async move {
            store
                .command_transaction(move |_tx| Box::pin(async move { Ok(()) }))
                .await
        }));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let read = tokio::time::timeout(Duration::from_secs(1), store.read_transaction()).await;
    assert!(
        matches!(read, Ok(Ok(_))),
        "a queued writer holds no pool connection"
    );
    holder.release.send(()).unwrap();
    holder.task.await.unwrap().unwrap();
    for waiter in waiters {
        waiter.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn a_command_that_waits_past_the_limit_is_busy() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = test_store(&dir).await;
    store.write_wait = Duration::from_millis(200);
    let store = Arc::new(store);
    let holder = spawn_holder(&store);
    holder.inside.await.unwrap();

    let ran = Arc::new(AtomicBool::new(false));
    let waiter = {
        let store = Arc::clone(&store);
        let ran = Arc::clone(&ran);
        tokio::spawn(async move {
            store
                .command_transaction(move |_tx| {
                    Box::pin(async move {
                        ran.store(true, Ordering::SeqCst);
                        Ok(())
                    })
                })
                .await
        })
    };
    let err = tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("the waiter answers within 2 s")
        .unwrap()
        .unwrap_err();
    assert!(matches!(&err, StorageError::WriteWaitTimedOut));
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(DomainError::Storage(err).code(), "storage_busy");

    holder.release.send(()).unwrap();
    holder.task.await.unwrap().unwrap();
    store
        .command_transaction(move |_tx| Box::pin(async move { Ok(()) }))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_cancelled_command_rolls_back_and_frees_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(test_store(&dir).await);
    let (inside_tx, inside_rx) = oneshot::channel::<()>();
    let actor = actor(&store, "worker");
    let holder = {
        let store = Arc::clone(&store);
        let inserted = actor.clone();
        tokio::spawn(async move {
            store
                .command_transaction(move |tx| {
                    Box::pin(async move {
                        insert_actor(tx, &inserted).await?;
                        inside_tx.send(()).unwrap();
                        std::future::pending::<()>().await;
                        Ok(())
                    })
                })
                .await
        })
    };
    inside_rx.await.unwrap();
    holder.abort();
    assert!(holder.await.unwrap_err().is_cancelled());

    let committed = tokio::time::timeout(
        Duration::from_secs(2),
        store.command_transaction(move |_tx| Box::pin(async move { Ok(()) })),
    )
    .await;
    assert!(
        matches!(committed, Ok(Ok(()))),
        "the turn is free after a cancelled command"
    );
    assert_eq!(get_actor(store.pool(), &actor.id).await.unwrap(), None);
}

#[tokio::test]
async fn a_failed_begin_releases_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let store = test_store(&dir).await;
    sqlx::query("DELETE FROM command_lock")
        .execute(store.pool())
        .await
        .unwrap();
    assert!(matches!(
        store.begin_command().await,
        Err(StorageError::Corrupt(_))
    ));
    assert!(store.write_turn.try_lock().is_ok());
}
