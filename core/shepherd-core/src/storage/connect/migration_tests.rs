use super::*;
use crate::commands::CommandContext;
use crate::model::{ActorKind, CommandId, EventType, ProjectCreate};
use crate::queries::ListParams;
use crate::storage::testing::{seed_actor, store_options, test_clock};

#[test]
fn every_migration_file_is_registered() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut on_disk: Vec<i64> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.split('_').next().unwrap().parse().unwrap()
        })
        .collect();
    on_disk.sort_unstable();
    let registered: Vec<i64> = MIGRATIONS.iter().map(|(version, _, _)| *version).collect();
    assert_eq!(registered, on_disk);
}

// Upgrade path through the production open: a database whose immutable
// events predate the revision floor is repaired on the next start.
#[tokio::test]
async fn open_repairs_legacy_immutable_event_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = seed_actor(&store, ActorKind::Human, "owner").await;
    let now = store.clock().now();
    let project = store
        .create_project(
            CommandContext {
                actor: owner.clone(),
                command_id: CommandId::generate(now),
                idempotency_key: uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
                request_hash: Some("legacy-fixture".into()),
                expected_revision: None,
            },
            ProjectCreate {
                name: "P".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
        .id;
    for event_type in ["session.recorded", "review.recorded"] {
        sqlx::query(
            "INSERT INTO events (action, reason, project_id, actor_id, command_id, type, \
                 resource_id, resource_revision, occurred_at, affected_ids) \
                 VALUES ('legacy', '', ?1, ?2, ?3, ?4, ?5, 0, '2026-09-14T00:00:00.000Z', '[]')",
        )
        .bind(project.to_string())
        .bind(owner.id.to_string())
        .bind(CommandId::generate(now).to_string())
        .bind(event_type)
        .bind(uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
        .execute(store.pool())
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 20261025000001")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;

    let store = open(store_options(dir.path(), "shepherd.db", clock))
        .await
        .unwrap();
    let history = store
        .list_history(&project, None, &ListParams::default())
        .await
        .unwrap();
    let immutable: Vec<i64> = history
        .items
        .iter()
        .filter(|event| {
            matches!(
                event.event_type,
                EventType::SessionRecorded | EventType::ReviewRecorded
            )
        })
        .map(|event| event.resource_revision)
        .collect();
    assert_eq!(immutable, vec![1, 1]);
}
