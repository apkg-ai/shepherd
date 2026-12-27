use chrono::{DateTime, Utc};
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, Row, Sqlite, Transaction};

use super::section::Section;
use super::tables::Table;
use crate::commands::live_actor;
use crate::error::DomainError;
use crate::model::{
    Actor, Capability, Dependency, DependencyLevel, Document, DocumentRevision, EpicId, Event,
    Goal, Project, ProjectId, Review, Session, Submission, TaskId, TaskType, require_capability,
};
use crate::queries::context::session_from_row;
use crate::queries::documents::{document_from_row, revision_from_row};
use crate::queries::graph::dependency_from_row;
use crate::queries::hierarchy::{
    attach_goal_counts, find_project, goal_from_row, task_type_from_row,
};
use crate::queries::history::event_from_row;
use crate::queries::submissions::{review_from_row, submission_from_row};
use crate::queries::views::{EpicView, TaskView, epic_views_in, task_views_in};
use crate::storage::Store;
use crate::storage::rows::{actor_from_row, parse_uuid};

const PAGE_SIZE: i64 = 200;

/// One page of a section's records, in their API resource shapes.
#[derive(Debug)]
pub enum ExportBatch {
    Goals(Vec<Goal>),
    Epics(Vec<EpicView>),
    Tasks(Vec<TaskView>),
    TaskTypes(Vec<TaskType>),
    Dependencies(Vec<Dependency>),
    Documents(Vec<Document>),
    DocumentRevisions(Vec<DocumentRevision>),
    Sessions(Vec<Session>),
    Submissions(Vec<Submission>),
    Reviews(Vec<Review>),
    Actors(Vec<Actor>),
    Events(Vec<Event>),
}

/// A whole-project export read from one snapshot (plan/13): every page comes
/// from the same read transaction, so concurrent commands never show through.
pub struct ExportReader {
    tx: Transaction<'static, Sqlite>,
    actor: Actor,
    project: Project,
    exported_at: DateTime<Utc>,
    page_size: i64,
    // Per section: index into its tables, and the last rowid read there.
    cursors: [(usize, i64); Section::ALL.len()],
    #[cfg(any(test, feature = "test-support"))]
    failpoint: u8,
    #[cfg(any(test, feature = "test-support"))]
    pages_read: usize,
}

impl Store {
    /// Authorizes the owner and pins the snapshot before any record is read,
    /// so every refusal arrives before the caller starts a response.
    pub async fn begin_export(
        &self,
        actor: &Actor,
        project: &ProjectId,
    ) -> Result<ExportReader, DomainError> {
        let mut tx = self.read_transaction().await?;
        let actor = live_actor(&mut tx, &actor.id).await?;
        require_capability(&actor, Capability::AdministerProject)?;
        let project = find_project(&mut tx, project)
            .await?
            .ok_or(DomainError::NotFound)?;
        Ok(ExportReader {
            tx,
            actor,
            project,
            exported_at: self.clock().now(),
            page_size: PAGE_SIZE,
            cursors: [(0, 0); Section::ALL.len()],
            #[cfg(any(test, feature = "test-support"))]
            failpoint: self.failpoint.load(std::sync::atomic::Ordering::SeqCst),
            #[cfg(any(test, feature = "test-support"))]
            pages_read: 0,
        })
    }
}

impl ExportReader {
    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn exported_at(&self) -> DateTime<Utc> {
        self.exported_at
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_page_size(mut self, page_size: i64) -> Self {
        self.page_size = page_size;
        self
    }

    /// Reads every page once and rewinds, so a damaged row in the snapshot
    /// surfaces before a caller commits to a response status.
    pub async fn verify(&mut self) -> Result<(), DomainError> {
        for section in Section::ALL {
            while self.next_page(section).await?.is_some() {}
        }
        self.cursors = [(0, 0); Section::ALL.len()];
        Ok(())
    }

    /// The next page of `section`, or `None` once the section is exhausted.
    pub async fn next_page(
        &mut self,
        section: Section,
    ) -> Result<Option<ExportBatch>, DomainError> {
        let slot = section as usize;
        loop {
            let (table_index, after) = self.cursors[slot];
            let Some(&table) = section.tables().get(table_index) else {
                return Ok(None);
            };
            self.check_failpoint()?;
            let rows = self.page(table, after).await?;
            let Some(last) = rows.last() else {
                self.cursors[slot] = (table_index + 1, 0);
                continue;
            };
            self.cursors[slot] = (table_index, last.try_get("export_rowid")?);
            return self.decode(table, rows).await.map(Some);
        }
    }

    async fn page(&mut self, table: Table, after: i64) -> Result<Vec<SqliteRow>, DomainError> {
        let query = AssertSqlSafe(format!(
            "SELECT rowid AS export_rowid, * FROM {} WHERE ({}) AND rowid > ?2 \
             ORDER BY rowid LIMIT ?3",
            table.name(),
            table.scope()
        ));
        Ok(sqlx::query(query)
            .bind(self.project.id.to_string())
            .bind(after)
            .bind(self.page_size)
            .fetch_all(&mut *self.tx)
            .await?)
    }

    async fn decode(
        &mut self,
        table: Table,
        rows: Vec<SqliteRow>,
    ) -> Result<ExportBatch, DomainError> {
        Ok(match table {
            Table::Goals => {
                let mut goals = decoded(&rows, goal_from_row)?;
                attach_goal_counts(&mut self.tx, &mut goals).await?;
                ExportBatch::Goals(goals)
            }
            Table::Epics => {
                let ids = ids(&rows, EpicId::from_uuid)?;
                let views = epic_views_in(
                    &mut self.tx,
                    &self.project.id,
                    &ids,
                    &self.actor,
                    self.exported_at,
                )
                .await?;
                ExportBatch::Epics(views)
            }
            Table::Tasks => {
                let ids = ids(&rows, TaskId::from_uuid)?;
                let views = task_views_in(
                    &mut self.tx,
                    &self.project.id,
                    &ids,
                    &self.actor,
                    self.exported_at,
                )
                .await?;
                ExportBatch::Tasks(views)
            }
            Table::TaskTypes => ExportBatch::TaskTypes(decoded(&rows, task_type_from_row)?),
            Table::EpicDependencies | Table::TaskDependencies => {
                let level = if table == Table::EpicDependencies {
                    DependencyLevel::Epic
                } else {
                    DependencyLevel::Task
                };
                ExportBatch::Dependencies(
                    rows.iter()
                        .map(|row| dependency_from_row(level, row))
                        .collect::<Result<_, _>>()?,
                )
            }
            Table::Documents => ExportBatch::Documents(decoded(&rows, document_from_row)?),
            Table::DocumentRevisions => {
                ExportBatch::DocumentRevisions(decoded(&rows, revision_from_row)?)
            }
            Table::Sessions => ExportBatch::Sessions(decoded(&rows, session_from_row)?),
            Table::Submissions => ExportBatch::Submissions(decoded(&rows, submission_from_row)?),
            Table::Reviews => ExportBatch::Reviews(decoded(&rows, review_from_row)?),
            Table::Actors => ExportBatch::Actors(
                rows.into_iter()
                    .map(actor_from_row)
                    .collect::<Result<_, _>>()?,
            ),
            Table::Events => ExportBatch::Events(decoded(&rows, event_from_row)?),
            Table::Projects => unreachable!("the project is read once, before any section"),
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    fn check_failpoint(&mut self) -> Result<(), DomainError> {
        if self.pages_read > 0 {
            crate::storage::failpoint::check(
                self.failpoint,
                crate::storage::failpoint::EXPORT_PAGE,
            )?;
        }
        self.pages_read += 1;
        Ok(())
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn check_failpoint(&mut self) -> Result<(), DomainError> {
        Ok(())
    }
}

fn decoded<T>(
    rows: &[SqliteRow],
    decode: fn(&SqliteRow) -> Result<T, DomainError>,
) -> Result<Vec<T>, DomainError> {
    rows.iter().map(decode).collect()
}

fn ids<T>(rows: &[SqliteRow], typed: fn(uuid::Uuid) -> T) -> Result<Vec<T>, DomainError> {
    rows.iter()
        .map(|row| {
            let id: String = row.try_get("id")?;
            Ok(typed(parse_uuid("id", &id)?))
        })
        .collect()
}
