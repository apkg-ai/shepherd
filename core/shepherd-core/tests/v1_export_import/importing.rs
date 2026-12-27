use std::collections::HashMap;

use shepherd_core::commands::Replay;
use shepherd_core::error::DomainError;
use shepherd_core::model::{Actor, Clock, ProjectId};
use shepherd_core::portability::{ImportOutcome, ImportRecord, ImportStaging, ImportTask, Section};
use shepherd_core::storage::Store;
use uuid::Uuid;

use crate::export::Exported;
use crate::fixtures::*;

/// An ExportDocument as the server's parser feeds it to core.
#[derive(Clone)]
pub struct Body {
    pub version: Option<String>,
    pub project: Option<ImportRecord>,
    pub sections: Vec<(Section, Vec<ImportRecord>)>,
}

impl From<&Exported> for Body {
    fn from(exported: &Exported) -> Self {
        let records = |section| -> Vec<ImportRecord> {
            match section {
                Section::Goals => wrap(&exported.goals, ImportRecord::Goal),
                Section::Epics => exported
                    .epics
                    .iter()
                    .map(|view| ImportRecord::Epic(view.epic.clone()))
                    .collect(),
                Section::Tasks => exported
                    .tasks
                    .iter()
                    .map(|view| {
                        ImportRecord::Task(ImportTask {
                            task: view.task.clone(),
                            selected_plan_revision_id: view
                                .selected_plan_revision_ids
                                .first()
                                .copied(),
                            accepted_plan_submission_id: view
                                .accepted_plan_submission_ids
                                .first()
                                .copied(),
                        })
                    })
                    .collect(),
                Section::TaskTypes => wrap(&exported.task_types, ImportRecord::TaskType),
                Section::Dependencies => wrap(&exported.dependencies, ImportRecord::Dependency),
                Section::Documents => wrap(&exported.documents, ImportRecord::Document),
                Section::DocumentRevisions => {
                    wrap(&exported.revisions, ImportRecord::DocumentRevision)
                }
                Section::Sessions => wrap(&exported.sessions, ImportRecord::Session),
                Section::Submissions => wrap(&exported.submissions, ImportRecord::Submission),
                Section::Reviews => wrap(&exported.reviews, ImportRecord::Review),
                Section::Actors => wrap(&exported.actors, ImportRecord::Actor),
                Section::Events => wrap(&exported.events, ImportRecord::Event),
            }
        };
        Body {
            version: Some("2.0.0".into()),
            project: exported.project.clone().map(ImportRecord::Project),
            sections: Section::ALL
                .into_iter()
                .map(|section| (section, records(section)))
                .collect(),
        }
    }
}

fn wrap<T: Clone>(items: &[T], into: fn(T) -> ImportRecord) -> Vec<ImportRecord> {
    items.iter().cloned().map(into).collect()
}

pub async fn stage(
    store: &Store,
    actor: &Actor,
    body: &Body,
) -> Result<ImportStaging, DomainError> {
    let mut staging = store.begin_import(actor).await?;
    if let Some(version) = &body.version {
        staging.version(version)?;
    }
    if let Some(project) = &body.project {
        staging.add(0, project.clone()).await?;
    }
    for (section, records) in &body.sections {
        staging.section(*section)?;
        for (index, record) in records.iter().enumerate() {
            staging.add(index, record.clone()).await?;
        }
    }
    Ok(staging)
}

pub async fn import(s: &Setup, body: &Body) -> Result<Replay<ImportOutcome>, DomainError> {
    let staging = stage(&s.store, &s.owner, body).await?;
    staging
        .commit(&s.store, &ctx(&s.owner, s.clock.now(), None), "import-hash")
        .await
}

pub async fn imported(s: &Setup, body: &Body) -> ProjectId {
    match import(s, body).await {
        Ok(outcome) => outcome.into_inner().project_id,
        Err(err) => panic!("import failed: {err:?}"),
    }
}

/// The whole old-to-new map, read back page by page.
pub async fn id_map(s: &Setup, project: ProjectId) -> HashMap<Uuid, Uuid> {
    let mut map = HashMap::new();
    let mut after = None;
    loop {
        let page = s
            .store
            .import_map_page(&s.owner, &project, after, 3)
            .await
            .unwrap();
        let Some(&(last, _)) = page.last() else {
            return map;
        };
        after = Some(last);
        map.extend(page);
    }
}

/// Row counts a failed import must leave untouched.
pub async fn footprint(store: &Store) -> Vec<i64> {
    let mut counts = Vec::new();
    for table in [
        "projects",
        "goals",
        "tasks",
        "actors",
        "events",
        "idempotency",
        "import_id_map",
    ] {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        counts.push(
            sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(store.pool())
                .await
                .unwrap(),
        );
    }
    counts
}

pub fn staging_is_empty(store: &Store) -> bool {
    std::fs::read_dir(store.staging_dir()).map_or(true, |mut entries| entries.next().is_none())
}

/// Every value in the database as quoted text, except the import map.
pub async fn dump(store: &Store) -> String {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
         AND name NOT IN ('_sqlx_migrations', 'import_id_map')",
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    let mut text = String::new();
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?1)")
            .bind(&table)
            .fetch_all(store.pool())
            .await
            .unwrap();
        let quoted: Vec<String> = columns.iter().map(|c| format!("quote({c})")).collect();
        let sql = format!("SELECT {} FROM {table}", quoted.join(" || ',' || "));
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_all(store.pool())
            .await
            .unwrap();
        text.push_str(&rows.join("\n"));
        text.push('\n');
    }
    text
}
