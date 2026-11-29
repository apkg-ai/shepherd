use std::fs;
use std::path::{Path, PathBuf};

use super::restore::prepare;
use super::{backup, finish_interrupted_restore};
use crate::commands::{CommandContext, IdentityPaths};
use crate::model::{Actor, CommandId, ProjectCreate};
use crate::storage::testing::{store_options, test_clock};
use crate::storage::{DaemonLock, FileReplayKeyProvider, StorageError, Store, open};

/// A data directory that has moved on since its backup: a rotated owner
/// token, an extra project and stale WAL sidecars.
struct DivergedInstall {
    _root: tempfile::TempDir,
    data: PathBuf,
    backup: PathBuf,
    old_token: Vec<u8>,
}

async fn open_store(data: &Path) -> Store {
    open(store_options(data, "shepherd.db", test_clock()))
        .await
        .unwrap()
}

async fn create_project(store: &Store, owner: &Actor, name: &str) {
    let now = store.clock().now();
    let ctx = CommandContext {
        actor: owner.clone(),
        command_id: CommandId::generate(now),
        idempotency_key: uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some(format!("create-{name}")),
        expected_revision: None,
        now,
    };
    let project = ProjectCreate {
        name: name.into(),
        description: None,
        settings: None,
    };
    store.create_project(ctx, project).await.unwrap();
}

async fn diverged_install() -> DivergedInstall {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let paths = IdentityPaths::new(&data);
    FileReplayKeyProvider::provision(&paths.replay_key()).unwrap();

    let store = open_store(&data).await;
    let owner = store.ensure_owner(&paths).await.unwrap().actor;
    create_project(&store, &owner, "kept").await;
    store.pool().close().await;
    let backup_dir = root.path().join("backup");
    backup(&data, &backup_dir).await.unwrap();

    let store = open_store(&data).await;
    store.reissue_owner_token(&paths).await.unwrap();
    create_project(&store, &owner, "dropped").await;
    store.pool().close().await;
    fs::write(data.join("shepherd.db-wal"), b"stale wal").unwrap();
    fs::write(data.join("shepherd.db-shm"), b"stale shm").unwrap();

    DivergedInstall {
        old_token: fs::read(paths.owner_token()).unwrap(),
        _root: root,
        data,
        backup: backup_dir,
    }
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

impl DivergedInstall {
    async fn assert_restored(&self, recovery: &str) {
        for name in ["owner-token", "replay-key"] {
            assert_eq!(
                fs::read(self.data.join(name)).unwrap(),
                fs::read(self.backup.join(name)).unwrap(),
                "{name} must come from the backup"
            );
        }
        let recovered = self.data.join(recovery);
        assert_eq!(
            fs::read(recovered.join("owner-token")).unwrap(),
            self.old_token
        );
        assert_eq!(
            entries(&recovered),
            [
                "owner-token",
                "replay-key",
                "shepherd.db",
                "shepherd.db-shm",
                "shepherd.db-wal"
            ]
        );
        assert_eq!(
            entries(&self.data),
            [
                "daemon.lock",
                "owner-token",
                recovery,
                "replay-key",
                "shepherd.db"
            ],
            "no journal, staging or stale sidecar may remain"
        );

        let store = open_store(&self.data).await;
        let names: Vec<String> = sqlx::query_scalar("SELECT name FROM projects ORDER BY name")
            .fetch_all(store.pool())
            .await
            .unwrap();
        assert_eq!(names, ["kept"]);
        let owner = store
            .ensure_owner(&IdentityPaths::new(&self.data))
            .await
            .unwrap();
        assert!(
            !owner.created,
            "the restored token must match the restored owner"
        );
        store.pool().close().await;
    }
}

#[tokio::test]
async fn an_interrupted_swap_finishes_from_every_step() {
    let probe = diverged_install().await;
    let steps = prepare(&probe.data, &probe.backup)
        .await
        .unwrap()
        .pending_moves(&probe.data)
        .len();
    // Database, two sidecars and two credentials retire; three files install.
    assert_eq!(steps, 8);

    for done in 0..=steps {
        let install = diverged_install().await;
        let journal = prepare(&install.data, &install.backup).await.unwrap();
        for (from, to) in journal.pending_moves(&install.data).into_iter().take(done) {
            fs::rename(from, to).unwrap();
        }

        let lock = DaemonLock::acquire(&install.data.join("daemon.lock")).unwrap();
        let finished = finish_interrupted_restore(&install.data, &lock).unwrap();
        drop(lock);
        assert_eq!(
            finished.as_deref(),
            Some(journal.recovery.as_str()),
            "step {done}"
        );
        install.assert_restored(&journal.recovery).await;
    }
}

#[tokio::test]
async fn a_rejected_backup_leaves_no_trace_in_the_data_directory() {
    let install = diverged_install().await;
    let before = entries(&install.data);
    fs::write(install.backup.join("owner-token"), b"tampered").unwrap();

    let err = prepare(&install.data, &install.backup).await.err().unwrap();
    assert!(
        matches!(err, StorageError::ChecksumMismatch { .. }),
        "{err}"
    );
    assert_eq!(entries(&install.data), before);
}

#[tokio::test]
async fn without_a_journal_there_is_nothing_to_finish() {
    let dir = tempfile::tempdir().unwrap();
    let lock = DaemonLock::acquire(&dir.path().join("daemon.lock")).unwrap();
    assert_eq!(finish_interrupted_restore(dir.path(), &lock).unwrap(), None);
}

#[tokio::test]
async fn a_journal_naming_paths_outside_the_data_directory_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let lock = DaemonLock::acquire(&dir.path().join("daemon.lock")).unwrap();
    for (staging, recovery) in [
        ("../.restore-staging-1", "recovery-1"),
        (".restore-staging-1", "recovery-1/../../etc"),
        ("elsewhere", "recovery-1"),
    ] {
        let journal = serde_json::json!({ "staging": staging, "recovery": recovery });
        fs::write(dir.path().join("restore-journal.json"), journal.to_string()).unwrap();
        let err = finish_interrupted_restore(dir.path(), &lock).unwrap_err();
        assert!(matches!(err, StorageError::Corrupt(_)), "{staging}: {err}");
    }
}
