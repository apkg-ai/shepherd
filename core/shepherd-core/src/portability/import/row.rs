use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{AssertSqlSafe, SqliteConnection};
use uuid::Uuid;

use super::ImportRecord;
use crate::error::DomainError;
use crate::model::{Event, LifecycleRecord, Revision};
use crate::queries::graph::dependency_table;
use crate::storage::StorageError;
use crate::storage::rows::format_ts;

enum Value {
    Text(Option<String>),
    Int(i64),
}

/// One staged row, bound column by column.
pub(super) struct Row {
    table: &'static str,
    columns: Vec<String>,
    values: Vec<Value>,
}

impl Row {
    fn new(table: &'static str) -> Self {
        Self {
            table,
            columns: Vec::new(),
            values: Vec::new(),
        }
    }

    fn push(mut self, column: impl Into<String>, value: Value) -> Self {
        self.columns.push(column.into());
        self.values.push(value);
        self
    }

    fn text(self, column: &str, value: impl ToString) -> Self {
        self.push(column, Value::Text(Some(value.to_string())))
    }

    fn optional(self, column: &str, value: Option<impl ToString>) -> Self {
        self.push(column, Value::Text(value.map(|value| value.to_string())))
    }

    fn int(self, column: &str, value: i64) -> Self {
        self.push(column, Value::Int(value))
    }

    fn flag(self, column: &str, value: bool) -> Self {
        self.int(column, i64::from(value))
    }

    fn time(self, column: &str, value: &DateTime<Utc>) -> Self {
        self.text(column, format_ts(value))
    }

    fn versioned(
        self,
        id: impl ToString,
        revision: Revision,
        created_at: &DateTime<Utc>,
        updated_at: &DateTime<Utc>,
    ) -> Self {
        self.text("id", id)
            .int("revision", revision.value())
            .time("created_at", created_at)
            .time("updated_at", updated_at)
    }

    fn lifecycle(self, prefix: &str, record: Option<&LifecycleRecord>) -> Self {
        self.push(
            format!("{prefix}_actor_id"),
            Value::Text(record.map(|record| record.actor_id.to_string())),
        )
        .push(
            format!("{prefix}_reason"),
            Value::Text(record.map(|record| record.reason.clone())),
        )
        .push(
            format!("{prefix}_created_at"),
            Value::Text(record.map(|record| format_ts(&record.created_at))),
        )
    }

    pub(super) async fn insert(self, conn: &mut SqliteConnection) -> Result<(), sqlx::Error> {
        let placeholders: Vec<String> = (1..=self.values.len()).map(|n| format!("?{n}")).collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            self.table,
            self.columns.join(", "),
            placeholders.join(", ")
        );
        let mut query = sqlx::query(AssertSqlSafe(sql));
        for value in self.values {
            query = match value {
                Value::Text(text) => query.bind(text),
                Value::Int(int) => query.bind(int),
            };
        }
        query.execute(conn).await.map(|_| ())
    }
}

fn json(value: &impl Serialize) -> Result<String, DomainError> {
    serde_json::to_string(value).map_err(|err| StorageError::Corrupt(err.to_string()).into())
}

fn id_list(ids: &[Uuid]) -> Result<String, DomainError> {
    json(&ids.iter().map(Uuid::to_string).collect::<Vec<_>>())
}

/// A staged event keeps its document position as id; the destination renumbers.
pub(super) fn event_row(index: i64, e: &Event) -> Result<Row, DomainError> {
    Ok(Row::new("events")
        .int("id", index + 1)
        .text("project_id", e.project_id)
        .text("actor_id", e.actor_id)
        .text("command_id", e.command_id)
        .text("type", e.event_type.as_str())
        .text("resource_id", e.resource_id)
        .int("resource_revision", e.resource_revision)
        .time("occurred_at", &e.occurred_at)
        .text("affected_ids", id_list(&e.affected_ids)?)
        .text("action", &e.action)
        .text("reason", &e.reason))
}

pub(super) fn row(record: &ImportRecord) -> Result<(Uuid, Row), DomainError> {
    Ok(match record {
        ImportRecord::Project(p) => (
            p.id.as_uuid(),
            Row::new("projects")
                .versioned(p.id, p.revision, &p.created_at, &p.updated_at)
                .text("name", &p.name)
                .text("description", &p.description)
                .text("settings", json(&p.settings)?)
                .flag("archived", p.archived)
                .lifecycle("archive", p.archive.as_ref()),
        ),
        ImportRecord::Goal(g) => (
            g.id.as_uuid(),
            Row::new("goals")
                .versioned(g.id, g.revision, &g.created_at, &g.updated_at)
                .text("project_id", g.project_id)
                .text("title", &g.title)
                .text("description", &g.description)
                .flag("archived", g.archived)
                .lifecycle("archive", g.archive.as_ref()),
        ),
        ImportRecord::Epic(e) => (
            e.id.as_uuid(),
            Row::new("epics")
                .versioned(e.id, e.revision, &e.created_at, &e.updated_at)
                .text("project_id", e.project_id)
                .text("goal_id", e.goal_id)
                .text("title", &e.title)
                .text("description", &e.description)
                .text("status", e.status.as_str())
                .flag("archived", e.archived)
                .lifecycle("block", e.block.as_ref())
                .lifecycle("archive", e.archive.as_ref())
                .lifecycle("cancellation", e.cancellation.as_ref()),
        ),
        ImportRecord::Task(import) => {
            let t = &import.task;
            (
                t.id.as_uuid(),
                Row::new("tasks")
                    .versioned(t.id, t.revision, &t.created_at, &t.updated_at)
                    .text("project_id", t.project_id)
                    .text("epic_id", t.epic_id)
                    .text("title", &t.title)
                    .text("description", &t.description)
                    .text("type_key", &t.type_key)
                    .text("status", t.status.as_str())
                    .text("phase", t.phase.as_str())
                    .flag("planning_required", t.planning_required)
                    .text("plan_review", t.plan_review.as_str())
                    .text("work_review", t.work_review.as_str())
                    .optional(
                        "selected_plan_revision_id",
                        import.selected_plan_revision_id,
                    )
                    .optional(
                        "accepted_plan_submission_id",
                        import.accepted_plan_submission_id,
                    )
                    .flag("archived", t.archived)
                    .int("attempt_count", t.attempt_count)
                    .lifecycle("block", t.block.as_ref())
                    .lifecycle("waiver", t.waiver.as_ref())
                    .lifecycle("archive", t.archive.as_ref())
                    .lifecycle("cancellation", t.cancellation.as_ref()),
            )
        }
        ImportRecord::TaskType(k) => (
            k.id.as_uuid(),
            Row::new("task_types")
                .versioned(k.id, k.revision, &k.created_at, &k.updated_at)
                .text("project_id", k.project_id)
                .text("key", &k.key)
                .text("label", &k.label)
                .flag("archived", k.archived)
                .flag("builtin", k.builtin)
                .flag("requires_pull_request", k.requires_pull_request)
                .flag("runs_last", k.runs_last),
        ),
        ImportRecord::Dependency(d) => (
            d.id.as_uuid(),
            Row::new(dependency_table(d.level))
                .versioned(d.id, d.revision, &d.created_at, &d.updated_at)
                .text("project_id", d.project_id)
                .text("dependent_id", d.dependent_id)
                .text("prerequisite_id", d.prerequisite_id),
        ),
        ImportRecord::Document(d) => (
            d.id.as_uuid(),
            Row::new("documents")
                .versioned(d.id, d.revision, &d.created_at, &d.updated_at)
                .text("project_id", d.project_id)
                .text("owner_kind", d.owner_kind.as_str())
                .text("owner_id", d.owner_id)
                .text("kind", d.kind.as_str())
                .text("title", &d.title)
                .text("latest_revision_id", d.latest_revision_id),
        ),
        ImportRecord::DocumentRevision(r) => (
            r.id.as_uuid(),
            Row::new("document_revisions")
                .text("id", r.id)
                .text("document_id", r.document_id)
                .int("number", r.number)
                .text("body", &r.body)
                .text("links", json(&r.links)?)
                .text("actor_id", r.actor_id)
                .time("created_at", &r.created_at),
        ),
        ImportRecord::Session(s) => (
            s.id,
            Row::new("sessions")
                .text("id", s.id)
                .text("task_id", s.task_id)
                .text("claim_id", s.claim_id)
                .text("actor_id", s.actor_id)
                .text("phase", s.phase.as_str())
                .time("started_at", &s.started_at)
                .time("ended_at", &s.ended_at)
                .text("outcome", s.outcome.as_str())
                .text("summary", &s.summary)
                .text("failure_reason", &s.failure_reason)
                .text("pull_request_url", &s.pull_request_url)
                .text("client", &s.client)
                .text("client_session_id", &s.client_session_id)
                .text("learnings", &s.learnings)
                .text("document_revision_ids", id_list(&s.document_revision_ids)?)
                .text("links", json(&s.links)?),
        ),
        ImportRecord::Submission(s) => (
            s.id,
            Row::new("submissions")
                .versioned(s.id, s.revision, &s.created_at, &s.updated_at)
                .text("task_id", s.task_id)
                .text("kind", s.kind.as_str())
                .text("producer_id", s.producer_id)
                .text("document_revision_ids", id_list(&s.document_revision_ids)?)
                .text("session_id", s.session_id)
                .text("policy", s.policy.as_str())
                .text("status", s.status.as_str())
                .int("created_context_revision", s.created_context_revision),
        ),
        ImportRecord::Review(r) => (
            r.id,
            Row::new("reviews")
                .text("id", r.id)
                .text("submission_id", r.submission_id)
                .text("actor_id", r.actor_id)
                .text("decision", r.decision.as_str())
                .text("reason", &r.reason)
                .time("created_at", &r.created_at),
        ),
        ImportRecord::Actor(a) => (
            a.id.as_uuid(),
            Row::new("actors")
                .text("id", a.id)
                .text("kind", a.kind.as_str())
                .text("label", &a.label)
                .flag("revoked", a.revoked)
                .time("created_at", &a.created_at),
        ),
        ImportRecord::Event(_) => unreachable!("events stage through event_row"),
    })
}
