use std::collections::BTreeSet;

use super::references::{id_columns, wire_field};
use super::staging::{Staging, pointer};
use crate::portability::tables::Table;

// A new id column must join the remap, or its old ids leak into the destination.
#[tokio::test]
async fn every_id_column_in_the_staged_schema_is_remapped() {
    let dir = tempfile::tempdir().unwrap();
    let mut staging = Staging::create(dir.path()).await.unwrap();
    let remapped: BTreeSet<(&str, &str)> = id_columns()
        .map(|(table, column, _)| (table.name(), column))
        .collect();
    for table in Table::ALL {
        let columns: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?1)")
            .bind(table.name())
            .fetch_all(staging.connection())
            .await
            .unwrap();
        assert!(!columns.is_empty(), "{} is staged", table.name());
        for column in columns {
            // client_session_id is the client's external id, not an imported record.
            // events.id is an integer rowid the destination renumbers, not a UUID.
            let names_an_id = column != "client_session_id"
                && !(table == Table::Events && column == "id")
                && (column == "id" || column.ends_with("_id") || column.ends_with("_ids"));
            assert_eq!(
                names_an_id,
                remapped.contains(&(table.name(), column.as_str())),
                "{}.{column}",
                table.name()
            );
        }
    }
}

#[tokio::test]
async fn staging_files_live_in_the_staging_directory_until_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let staging_dir = dir.path().join("staging");
    let staging = Staging::create(&staging_dir).await.unwrap();
    let files: Vec<_> = std::fs::read_dir(&staging_dir).unwrap().collect();
    assert_eq!(files.len(), 1);
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(files[0].as_ref().unwrap().path())
            .unwrap()
            .permissions(),
    );
    assert_eq!(mode & 0o777, 0o600, "staged content is owner-only");
    drop(staging);
    assert_eq!(std::fs::read_dir(&staging_dir).unwrap().count(), 0);
}

#[test]
fn pointers_name_the_wire_member() {
    assert_eq!(pointer("project", 0, "name"), "/project/name");
    assert_eq!(pointer("tasks", 3, ""), "/tasks/3");
    assert_eq!(
        pointer("tasks", 3, &wire_field("cancellation_actor_id")),
        "/tasks/3/cancellations/0/actor_id"
    );
    assert_eq!(
        wire_field("selected_plan_revision_id"),
        "selected_plan_revision_ids/0"
    );
    assert_eq!(wire_field("goal_id"), "goal_id");
}
