use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use super::section::Section;
use crate::commands::{CommandContext, Replay, Stamp, live_actor};
use crate::error::DomainError;
use crate::model::{
    Actor, Capability, Document, DocumentRevision, Epic, Event, Goal, Project, ProjectId, Review,
    Session, Submission, Task, TaskType, require_capability,
};
use crate::model::{Dependency, typed_id_serde};
use crate::storage::rows::parse_uuid;
use crate::storage::{EXPORT_VERSION, StorageError, Store};

mod checks;
mod merge;
mod references;
mod row;
mod staging;
mod transform;

pub(crate) use staging::STAGING_PREFIX;

typed_id_serde!(serde_project_id, ProjectId);

/// Stored on every import event and on each submission the import withdraws.
pub const IMPORT_REASON: &str = "imported from a project export";
const IMPORT_ACTION: &str = "system.import";
const CREATED: i64 = 201;

/// One record of an ExportDocument, already schema-valid.
#[derive(Debug, Clone)]
pub enum ImportRecord {
    Project(Project),
    Goal(Goal),
    Epic(Epic),
    Task(ImportTask),
    TaskType(TaskType),
    Dependency(Dependency),
    Document(Document),
    DocumentRevision(DocumentRevision),
    Session(Session),
    Submission(Submission),
    Review(Review),
    Actor(Actor),
    Event(Event),
}

/// A task with the plan links its export view carries.
#[derive(Debug, Clone)]
pub struct ImportTask {
    pub task: Task,
    pub selected_plan_revision_id: Option<Uuid>,
    pub accepted_plan_submission_id: Option<Uuid>,
}

/// The sealed replay payload: the map itself is read back from `import_id_map`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportOutcome {
    #[serde(with = "serde_project_id")]
    pub project_id: ProjectId,
}

impl ImportRecord {
    /// The ExportDocument member this record belongs to; None for `project`.
    pub fn section(&self) -> Option<Section> {
        Some(match self {
            ImportRecord::Project(_) => return None,
            ImportRecord::Goal(_) => Section::Goals,
            ImportRecord::Epic(_) => Section::Epics,
            ImportRecord::Task(_) => Section::Tasks,
            ImportRecord::TaskType(_) => Section::TaskTypes,
            ImportRecord::Dependency(_) => Section::Dependencies,
            ImportRecord::Document(_) => Section::Documents,
            ImportRecord::DocumentRevision(_) => Section::DocumentRevisions,
            ImportRecord::Session(_) => Section::Sessions,
            ImportRecord::Submission(_) => Section::Submissions,
            ImportRecord::Review(_) => Section::Reviews,
            ImportRecord::Actor(_) => Section::Actors,
            ImportRecord::Event(_) => Section::Events,
        })
    }
}

/// An owner-only import staged in its own temporary database (plan/13); the
/// file is deleted when this value drops, whether or not it committed.
pub struct ImportStaging {
    staging: staging::Staging,
    version: bool,
    sections: HashSet<Section>,
    project: bool,
}

impl Store {
    /// Authorizes the caller before any body byte is read.
    pub async fn begin_import(&self, actor: &Actor) -> Result<ImportStaging, DomainError> {
        let mut tx = self.read_transaction().await?;
        let actor = live_actor(&mut tx, &actor.id).await?;
        require_capability(&actor, Capability::AdministerProject)?;
        drop(tx);
        Ok(ImportStaging {
            staging: staging::Staging::create(self.staging_dir()).await?,
            version: false,
            sections: HashSet::new(),
            project: false,
        })
    }

    /// One page of an import's old-to-new ID map, in old-ID order.
    pub async fn import_map_page(
        &self,
        actor: &Actor,
        project: &ProjectId,
        after: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<(Uuid, Uuid)>, DomainError> {
        require_capability(actor, Capability::AdministerProject)?;
        let rows = sqlx::query(
            "SELECT old_id, new_id FROM import_id_map WHERE project_id = ?1 AND old_id > ?2 \
             ORDER BY old_id LIMIT ?3",
        )
        .bind(project.to_string())
        .bind(after.map(|id| id.to_string()).unwrap_or_default())
        .bind(limit)
        .fetch_all(self.pool())
        .await
        .map_err(StorageError::from)?;
        rows.iter()
            .map(|row| {
                let old: String = row.try_get("old_id").map_err(StorageError::from)?;
                let new: String = row.try_get("new_id").map_err(StorageError::from)?;
                Ok((
                    parse_uuid("import_id_map.old_id", &old)?,
                    parse_uuid("import_id_map.new_id", &new)?,
                ))
            })
            .collect()
    }
}

impl ImportStaging {
    pub fn version(&mut self, version: &str) -> Result<(), DomainError> {
        if std::mem::replace(&mut self.version, true) {
            return Err(invalid("/version", "appears more than once"));
        }
        if version != EXPORT_VERSION {
            return Err(invalid(
                "/version",
                format!("only export version {EXPORT_VERSION} can be imported"),
            ));
        }
        Ok(())
    }

    /// Marks a member as present; its records follow through `add`.
    pub fn section(&mut self, section: Section) -> Result<(), DomainError> {
        if !self.sections.insert(section) {
            return Err(invalid(
                format!("/{}", section.name()),
                "appears more than once",
            ));
        }
        Ok(())
    }

    /// Stages one record; `index` is its position in its member's array.
    pub async fn add(&mut self, index: usize, record: ImportRecord) -> Result<(), DomainError> {
        if matches!(record, ImportRecord::Project(_)) && std::mem::replace(&mut self.project, true)
        {
            return Err(invalid("/project", "appears more than once"));
        }
        self.staging.add(index, &record).await
    }

    /// Validates, remaps and merges in one transaction; a replay of the same
    /// request returns the first outcome without staging checks.
    pub async fn commit(
        mut self,
        store: &Store,
        ctx: &CommandContext,
        request_hash: &str,
    ) -> Result<Replay<ImportOutcome>, DomainError> {
        {
            let mut tx = store.read_transaction().await?;
            live_actor(&mut tx, &ctx.actor.id).await?;
            let now = store.clock().now();
            if let Some(outcome) = store
                .stored_response(&mut tx, ctx, request_hash, now)
                .await?
            {
                return Ok(Replay::Replayed(outcome));
            }
        }
        self.require_members()?;
        let conn = self.staging.connection();
        checks::run(conn).await?;
        transform::run(conn, store.clock().now()).await?;
        let project_id = new_project_id(conn).await?;
        let (actor_id, command_id) = (ctx.actor.id, ctx.command_id);
        #[cfg(any(test, feature = "test-support"))]
        let fp = store.failpoint.load(std::sync::atomic::Ordering::Relaxed);
        let (staged, _file) = self.staging.into_parts();
        store
            .idempotent_transaction(ctx, request_hash, CREATED, move |tx, now| {
                Box::pin(async move {
                    let mut staged = staged;
                    let stamp = Stamp {
                        actor_id,
                        command_id,
                        now,
                    };
                    merge::copy_rows(&mut staged, tx).await?;
                    #[cfg(any(test, feature = "test-support"))]
                    crate::storage::failpoint::check(fp, crate::storage::failpoint::IMPORT_MERGE)?;
                    merge::append_import_events(&mut staged, tx, &project_id, &stamp).await?;
                    merge::copy_id_map(&mut staged, tx, &project_id).await?;
                    Ok(ImportOutcome { project_id })
                })
            })
            .await
    }

    /// Caps the staging database (SQLITE_FULL past it) to exercise 507.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn limit_pages(&mut self, pages: i64) -> Result<(), DomainError> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "PRAGMA max_page_count = {pages}"
        )))
        .execute(self.staging.connection())
        .await
        .map_err(StorageError::from)?;
        Ok(())
    }

    fn require_members(&self) -> Result<(), DomainError> {
        if !self.version {
            return Err(invalid("/version", "is required"));
        }
        if !self.project {
            return Err(invalid("/project", "is required"));
        }
        match Section::ALL
            .into_iter()
            .find(|section| !self.sections.contains(section))
        {
            Some(missing) => Err(invalid(format!("/{}", missing.name()), "is required")),
            None => Ok(()),
        }
    }
}

async fn new_project_id(conn: &mut sqlx::SqliteConnection) -> Result<ProjectId, DomainError> {
    let id: String = sqlx::query_scalar("SELECT id FROM projects")
        .fetch_one(conn)
        .await
        .map_err(StorageError::from)?;
    Ok(ProjectId::from_uuid(parse_uuid("projects.id", &id)?))
}

fn invalid(pointer: impl Into<String>, message: impl Into<String>) -> DomainError {
    DomainError::InvalidImport {
        pointer: pointer.into(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests;
