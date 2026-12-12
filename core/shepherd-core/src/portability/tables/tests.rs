use std::collections::BTreeSet;

use sqlx::AssertSqlSafe;

use super::*;
use crate::storage::{Store, open, testing};

async fn store(dir: &tempfile::TempDir) -> Store {
    open(testing::store_options(
        dir.path(),
        "shepherd.db",
        testing::test_clock(),
    ))
    .await
    .unwrap()
}

async fn actor_references(store: &Store, table: Table) -> BTreeSet<String> {
    let by_key: Vec<String> = sqlx::query_scalar(
        "SELECT \"from\" FROM pragma_foreign_key_list(?1) WHERE \"table\" = 'actors'",
    )
    .bind(table.name())
    .fetch_all(store.pool())
    .await
    .unwrap();
    let by_name: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM pragma_table_info(?1) \
         WHERE name LIKE '%actor_id' OR name = 'producer_id'",
    )
    .bind(table.name())
    .fetch_all(store.pool())
    .await
    .unwrap();
    by_key.into_iter().chain(by_name).collect()
}

#[tokio::test]
async fn actor_columns_cover_every_actor_reference_in_the_schema() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    let mut listed: BTreeSet<(&str, String)> = ACTOR_COLUMNS
        .iter()
        .map(|(table, column)| (table.name(), (*column).to_string()))
        .collect();
    for table in Table::ALL.into_iter().filter(|t| *t != Table::Actors) {
        for column in actor_references(&store, table).await {
            assert!(
                listed.remove(&(table.name(), column.clone())),
                "{}.{column} references an actor but is not in ACTOR_COLUMNS",
                table.name()
            );
        }
    }
    assert!(
        listed.is_empty(),
        "listed columns missing from the schema: {listed:?}"
    );
}

#[tokio::test]
async fn every_scope_is_valid_sql_for_its_table() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir).await;
    for table in Table::ALL {
        let query = AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM {} WHERE {}",
            table.name(),
            table.scope()
        ));
        let count: i64 = sqlx::query_scalar(query)
            .bind(uuid::Uuid::nil().to_string())
            .fetch_one(store.pool())
            .await
            .unwrap_or_else(|err| panic!("{}: {err}", table.name()));
        assert_eq!(count, 0, "{}", table.name());
    }
}
