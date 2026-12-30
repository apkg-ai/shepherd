mod measure;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

pub use measure::CONTEXT_BUDGET_BYTES;
use measure::{BudgetFill, mandatory_json, measured};

use super::hierarchy::{goal_row, project_row, task_type_requires_pull_request};
use super::learnings::learning_from_row;
use super::submissions::{review_from_row, submission_from_row};
use super::views::{EpicView, TaskView, epic_view_in, task_view_in};
use crate::commands::revision_row;
use crate::error::DomainError;
use crate::model::{
    Actor, ActorId, Claim, ClaimPhase, Dependency, DependencyLevel, DocumentRevision,
    DocumentRevisionId, Goal, Learning, Project, ProjectId, Review, Session, SessionOutcome,
    Submission, TaskId,
};
use crate::queries::claims::claim_from_row;
use crate::queries::documents::revision_from_row;
use crate::queries::graph::dependency_from_row;
use crate::storage::rows::{format_ts, parse_ts, parse_uuid};
use crate::storage::{StorageError, Store};

// Contract caps per ContextBundle section; queries fetch cap+1 to detect more rows.
const DOCUMENTS_CAP: usize = 100;
const RECENT_CAP: usize = 20;
const LEARNINGS_CAP: usize = 100;
const SIBLING_CLAIMS_CAP: usize = 100;
const DEPENDENCIES_CAP: usize = 2_000;

/// Context for one task as the caller sees it, read from one snapshot (plan/05).
#[derive(Debug)]
pub struct ContextBundle {
    pub task: TaskView,
    pub epic: EpicView,
    pub goal: Goal,
    pub project: Project,
    pub selected_plan: Vec<DocumentRevision>,
    pub memory: Vec<DocumentRevision>,
    pub documents: Vec<DocumentRevision>,
    pub submissions: Vec<Submission>,
    pub reviews: Vec<Review>,
    pub sessions: Vec<Session>,
    pub epic_learnings: Vec<Learning>,
    pub dependencies: Vec<Dependency>,
    pub sibling_claims: Vec<Claim>,
    pub truncated: bool,
    pub pull_request_required: bool,
    pub continuation_paths: Vec<String>,
}

pub(crate) fn session_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<Session, DomainError> {
    let id: String = row.try_get("id")?;
    let task_id: String = row.try_get("task_id")?;
    let claim_id: String = row.try_get("claim_id")?;
    let actor_id: String = row.try_get("actor_id")?;
    let phase: String = row.try_get("phase")?;
    let started_at: String = row.try_get("started_at")?;
    let ended_at: String = row.try_get("ended_at")?;
    let outcome: String = row.try_get("outcome")?;
    let document_revision_ids: String = row.try_get("document_revision_ids")?;
    let links: String = row.try_get("links")?;
    let revision_ids: Vec<String> = serde_json::from_str(&document_revision_ids)
        .map_err(|err| StorageError::Corrupt(format!("sessions.document_revision_ids: {err}")))?;
    Ok(Session {
        id: parse_uuid("sessions.id", &id)?,
        task_id: TaskId::from_uuid(parse_uuid("sessions.task_id", &task_id)?),
        claim_id: parse_uuid("sessions.claim_id", &claim_id)?,
        actor_id: ActorId::from_uuid(parse_uuid("sessions.actor_id", &actor_id)?),
        // The sessions CHECK allows plan/execute only; anything else is corrupt.
        phase: match ClaimPhase::parse(&phase) {
            Some(ClaimPhase::Plan) => ClaimPhase::Plan,
            Some(ClaimPhase::Execute) => ClaimPhase::Execute,
            _ => return Err(StorageError::Corrupt(format!("sessions.phase: {phase}")).into()),
        },
        started_at: parse_ts("sessions.started_at", &started_at)?,
        ended_at: parse_ts("sessions.ended_at", &ended_at)?,
        outcome: SessionOutcome::parse(&outcome)
            .ok_or_else(|| StorageError::Corrupt(format!("sessions.outcome: {outcome}")))?,
        summary: row.try_get("summary")?,
        failure_reason: row.try_get("failure_reason")?,
        pull_request_url: row.try_get("pull_request_url")?,
        client: row.try_get("client")?,
        client_session_id: row.try_get("client_session_id")?,
        learnings: row.try_get("learnings")?,
        document_revision_ids: revision_ids
            .iter()
            .map(|id| parse_uuid("sessions.document_revision_ids", id))
            .collect::<Result<Vec<_>, _>>()?,
        links: serde_json::from_str(&links)
            .map_err(|err| StorageError::Corrupt(format!("sessions.links: {err}")))?,
    })
}

async fn task_context(
    conn: &mut SqliteConnection,
    project_id: &ProjectId,
    task_id: &TaskId,
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<ContextBundle, DomainError> {
    let now_ts = format_ts(&now);
    let task = task_view_in(conn, project_id, *task_id, actor, now).await?;
    // A task without its ownership chain is corrupt, not absent.
    let missing = |what: &str| StorageError::Corrupt(format!("context: missing {what}"));
    let epic = match epic_view_in(conn, project_id, task.task.epic_id, actor, now).await {
        Err(DomainError::NotFound) => return Err(missing("epic").into()),
        found => found?,
    };
    let goal = goal_row(conn, project_id, &epic.epic.goal_id)
        .await?
        .ok_or_else(|| missing("goal"))?;
    let project = project_row(conn, project_id)
        .await?
        .ok_or_else(|| missing("project"))?;

    // The pinned selected revision, never the document's mutable latest (plan/05).
    let mut selected_plan = Vec::new();
    for id in &task.selected_plan_revision_ids {
        let revision = revision_row(conn, project_id, &DocumentRevisionId::from_uuid(*id))
            .await?
            .ok_or_else(|| missing("selected plan revision"))?;
        selected_plan.push(revision);
    }

    let project_text = project_id.to_string();
    let task_text = task_id.to_string();
    let epic_text = epic.epic.id.to_string();

    // The project memory's latest revision; mandatory like the selected plan.
    let mut memory = Vec::new();
    if project.settings.memory {
        let row = sqlx::query(
            "SELECT dr.id, dr.document_id, dr.number, dr.body, dr.links, dr.actor_id, \
             dr.created_at FROM documents d JOIN document_revisions dr \
             ON dr.id = d.latest_revision_id \
             WHERE d.project_id = ?1 AND d.kind = 'memory'",
        )
        .bind(&project_text)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = row {
            memory.push(revision_from_row(&row)?);
        }
    }

    let pull_request_required =
        task_type_requires_pull_request(&mut *conn, project_id, &task.task.type_key).await?;

    // Latest committed revisions of project- and epic-owned documents, newest
    // revision first. A metadata pass bounds body I/O to roughly one budget:
    // characters lower-bound serialized bytes, so once the running total
    // passes the whole budget that candidate cannot fit and later ones never
    // will — it is still fetched so BudgetFill records the cut.
    let candidate_rows = sqlx::query(
        "SELECT dr.id, LENGTH(dr.body) AS body_chars \
         FROM documents d JOIN document_revisions dr ON dr.id = d.latest_revision_id \
         WHERE d.project_id = ?1 AND d.kind <> 'memory' \
         AND ((d.owner_kind = 'project' AND d.owner_id = ?1) \
         OR (d.owner_kind = 'epic' AND d.owner_id = ?2)) \
         ORDER BY dr.created_at DESC, dr.id DESC LIMIT ?3",
    )
    .bind(&project_text)
    .bind(&epic_text)
    .bind(DOCUMENTS_CAP as i64 + 1)
    .fetch_all(&mut *conn)
    .await?;
    let mut wanted: Vec<String> = Vec::new();
    let mut body_chars_total: i64 = 0;
    for row in &candidate_rows {
        wanted.push(row.try_get("id")?);
        body_chars_total += row.try_get::<i64, _>("body_chars")?;
        if body_chars_total > CONTEXT_BUDGET_BYTES as i64 {
            break;
        }
    }
    let mut documents = Vec::with_capacity(wanted.len());
    if !wanted.is_empty() {
        let mut builder = QueryBuilder::<Sqlite>::new(
            "SELECT dr.id, dr.document_id, dr.number, dr.body, dr.links, dr.actor_id, \
             dr.created_at FROM document_revisions dr WHERE dr.id IN (",
        );
        let mut ids = builder.separated(", ");
        for id in &wanted {
            ids.push_bind(id.clone());
        }
        builder.push(")");
        let rows = builder.build().fetch_all(&mut *conn).await?;
        let mut by_id = HashMap::new();
        for row in &rows {
            let revision = revision_from_row(row)?;
            by_id.insert(revision.id.to_string(), revision);
        }
        for id in &wanted {
            documents.push(
                by_id
                    .remove(id)
                    .ok_or_else(|| StorageError::Corrupt(format!("context: lost revision {id}")))?,
            );
        }
    }

    let session_rows = sqlx::query(
        "SELECT id, task_id, claim_id, actor_id, phase, started_at, ended_at, outcome, \
         summary, failure_reason, pull_request_url, client, client_session_id, learnings, \
         document_revision_ids, links \
         FROM sessions WHERE task_id = ?1 ORDER BY ended_at DESC, id DESC LIMIT ?2",
    )
    .bind(&task_text)
    .bind(RECENT_CAP as i64 + 1)
    .fetch_all(&mut *conn)
    .await?;
    let sessions = session_rows
        .iter()
        .map(session_from_row)
        .collect::<Result<Vec<_>, _>>()?;

    let submission_rows = sqlx::query(
        "SELECT id, revision, created_at, updated_at, task_id, kind, producer_id, \
         document_revision_ids, session_id, policy, status, created_context_revision \
         FROM submissions WHERE task_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
    )
    .bind(&task_text)
    .bind(RECENT_CAP as i64 + 1)
    .fetch_all(&mut *conn)
    .await?;
    let submissions = submission_rows
        .iter()
        .map(submission_from_row)
        .collect::<Result<Vec<_>, _>>()?;

    let review_rows = sqlx::query(
        "SELECT r.id, r.submission_id, r.actor_id, r.decision, r.reason, r.created_at \
         FROM reviews r JOIN submissions s ON s.id = r.submission_id \
         WHERE s.task_id = ?1 ORDER BY r.created_at DESC, r.id DESC LIMIT ?2",
    )
    .bind(&task_text)
    .bind(RECENT_CAP as i64 + 1)
    .fetch_all(&mut *conn)
    .await?;
    let reviews = review_rows
        .iter()
        .map(review_from_row)
        .collect::<Result<Vec<_>, _>>()?;

    // Accepted learnings of the epic's other tasks; memory off means no query.
    let mut epic_learnings = Vec::new();
    if project.settings.memory {
        let learning_rows = sqlx::query(
            "SELECT s.id AS session_id, s.task_id, s.actor_id, s.ended_at AS recorded_at, \
             s.learnings AS body FROM sessions s \
             JOIN submissions sub ON sub.session_id = s.id \
             JOIN tasks t ON t.id = sub.task_id \
             WHERE t.project_id = ?1 AND t.epic_id = ?2 AND t.id <> ?3 \
             AND sub.kind = 'work' AND sub.status = 'accepted' AND s.learnings <> '' \
             ORDER BY s.ended_at DESC, s.id DESC LIMIT ?4",
        )
        .bind(&project_text)
        .bind(&epic_text)
        .bind(&task_text)
        .bind(LEARNINGS_CAP as i64 + 1)
        .fetch_all(&mut *conn)
        .await?;
        epic_learnings = learning_rows
            .iter()
            .map(learning_from_row)
            .collect::<Result<Vec<_>, _>>()?;
    }

    // Sibling awareness: effective-active claims on other tasks of this epic.
    let sibling_rows = sqlx::query(
        "SELECT c.id, c.task_id, c.actor_id, c.phase, c.submission_id, c.acquired_at, \
         c.expires_at, 'active' AS effective_status, c.task_revision, c.plan_revision_id \
         FROM claims c JOIN tasks t ON t.id = c.task_id \
         WHERE t.project_id = ?1 AND t.epic_id = ?2 AND c.task_id <> ?3 \
         AND c.status = 'active' AND c.expires_at > ?4 \
         ORDER BY c.acquired_at DESC, c.id DESC LIMIT ?5",
    )
    .bind(&project_text)
    .bind(&epic_text)
    .bind(&task_text)
    .bind(&now_ts)
    .bind(SIBLING_CLAIMS_CAP as i64 + 1)
    .fetch_all(&mut *conn)
    .await?;
    let sibling_claims = sibling_rows
        .iter()
        .map(claim_from_row)
        .collect::<Result<Vec<_>, _>>()?;

    // Epic links touching this epic, then task links touching this task.
    let mut dependencies = Vec::new();
    for (level, table, scope) in [
        (DependencyLevel::Epic, "epic_dependencies", &epic_text),
        (DependencyLevel::Task, "task_dependencies", &task_text),
    ] {
        // AssertSqlSafe: interpolates a compile-time table name only.
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT id, revision, created_at, updated_at, project_id, dependent_id, \
             prerequisite_id FROM {table} WHERE project_id = ?1 \
             AND (dependent_id = ?2 OR prerequisite_id = ?2) \
             ORDER BY created_at ASC, id ASC LIMIT ?3"
        )))
        .bind(&project_text)
        .bind(scope)
        .bind(DEPENDENCIES_CAP as i64 + 1)
        .fetch_all(&mut *conn)
        .await?;
        for row in &rows {
            dependencies.push(dependency_from_row(level, row)?);
        }
    }

    assemble(
        task,
        epic,
        goal,
        project,
        selected_plan,
        memory,
        documents,
        sessions,
        submissions,
        reviews,
        epic_learnings,
        sibling_claims,
        dependencies,
        pull_request_required,
    )
}

// The continuation path names the larger mandatory revision (plan/05): the
// selected plan or the project memory, ties to the plan.
fn oversized_mandatory_path(
    prefix: &str,
    selected_plan: &[DocumentRevision],
    memory: &[DocumentRevision],
) -> Result<String, DomainError> {
    let pick = match (selected_plan.first(), memory.first()) {
        (Some(plan), Some(memory)) => {
            if measured(memory)? > measured(plan)? {
                memory
            } else {
                plan
            }
        }
        (Some(plan), None) => plan,
        (None, Some(memory)) => memory,
        (None, None) => {
            return Err(StorageError::Corrupt(
                "context: mandatory fields alone exceed the budget".into(),
            )
            .into());
        }
    };
    Ok(format!("{prefix}/document-revisions/{}", pick.id))
}

#[expect(clippy::too_many_arguments)]
fn assemble(
    task: TaskView,
    epic: EpicView,
    goal: Goal,
    project: Project,
    selected_plan: Vec<DocumentRevision>,
    memory: Vec<DocumentRevision>,
    documents: Vec<DocumentRevision>,
    sessions: Vec<Session>,
    submissions: Vec<Submission>,
    reviews: Vec<Review>,
    epic_learnings: Vec<Learning>,
    sibling_claims: Vec<Claim>,
    dependencies: Vec<Dependency>,
    pull_request_required: bool,
) -> Result<ContextBundle, DomainError> {
    let prefix = format!("/api/v1/projects/{}", project.id);
    let task_id = task.task.id;
    let sessions_path = format!("{prefix}/tasks/{task_id}/sessions");
    // Reviews hang off submissions (one review max per submission), so both
    // sections continue through the submissions collection.
    let submissions_path = format!("{prefix}/submissions?task_id={task_id}");
    let document_paths = [
        format!(
            "{prefix}/documents?owner_kind=project&owner_id={}",
            project.id
        ),
        format!(
            "{prefix}/documents?owner_kind=epic&owner_id={}",
            epic.epic.id
        ),
    ];
    let claims_path = format!("{prefix}/claims?active=true");
    let dependencies_path = format!("{prefix}/dependencies");
    let learnings_path = format!("{prefix}/epics/{}/learnings", epic.epic.id);

    let mut mandatory = measured(&mandatory_json(&task, &epic, &goal, &project))?;
    for revision in selected_plan.iter().chain(memory.iter()) {
        mandatory += measured(revision)? + 1;
    }
    if mandatory > CONTEXT_BUDGET_BYTES {
        // Only the selected plan and the memory can push mandatory content
        // past the budget (entity field limits sum well below it); name the
        // larger revision rather than silently dropping it (plan/05).
        let continuation = oversized_mandatory_path(&prefix, &selected_plan, &memory)?;
        return Err(DomainError::ContextTooLarge { continuation });
    }

    // Reserve worst-case continuation bytes so emitting paths never overflows.
    let reserve: usize = [
        &sessions_path,
        &submissions_path,
        &learnings_path,
        &document_paths[0],
        &document_paths[1],
        &claims_path,
        &dependencies_path,
    ]
    .iter()
    .map(|path| path.len() + 3)
    .sum();
    // Sections that would cut if no item fits, with the paths they would emit.
    let cut_sections: [(bool, &[String]); 7] = [
        (!sessions.is_empty(), std::slice::from_ref(&sessions_path)),
        (!reviews.is_empty(), std::slice::from_ref(&submissions_path)),
        (
            !submissions.is_empty(),
            std::slice::from_ref(&submissions_path),
        ),
        (
            !epic_learnings.is_empty(),
            std::slice::from_ref(&learnings_path),
        ),
        (!documents.is_empty(), &document_paths),
        (
            !sibling_claims.is_empty(),
            std::slice::from_ref(&claims_path),
        ),
        (
            !dependencies.is_empty(),
            std::slice::from_ref(&dependencies_path),
        ),
    ];
    let budget_left = CONTEXT_BUDGET_BYTES - mandatory;
    let remaining = if budget_left >= reserve {
        budget_left - reserve
    } else {
        // The worst-case reserve cannot be satisfied: no item fits, so every
        // non-empty section cuts. Charge the exact emitted path set instead;
        // when even that overflows, only the selected plan or the memory can
        // have pushed mandatory into this window (plan/05).
        let mut emitted: Vec<&str> = Vec::new();
        for (non_empty, paths) in cut_sections {
            if non_empty {
                for path in paths {
                    let path = path.as_str();
                    if !emitted.contains(&path) {
                        emitted.push(path);
                    }
                }
            }
        }
        if emitted.is_empty() {
            budget_left
        } else {
            let paths_cost: usize =
                emitted.iter().map(|path| path.len() + 2).sum::<usize>() + emitted.len() - 1;
            if paths_cost > budget_left {
                let continuation = oversized_mandatory_path(&prefix, &selected_plan, &memory)?;
                return Err(DomainError::ContextTooLarge { continuation });
            }
            budget_left - paths_cost
        }
    };
    let mut fill = BudgetFill {
        remaining,
        open: true,
        truncated: false,
        continuation_paths: Vec::new(),
    };

    // Fixed priority (plan/05 listing order, unranked sections last).
    let sessions = fill.take(sessions, RECENT_CAP, std::slice::from_ref(&sessions_path))?;
    let reviews = fill.take(reviews, RECENT_CAP, std::slice::from_ref(&submissions_path))?;
    let submissions = fill.take(
        submissions,
        RECENT_CAP,
        std::slice::from_ref(&submissions_path),
    )?;
    let epic_learnings = fill.take(
        epic_learnings,
        LEARNINGS_CAP,
        std::slice::from_ref(&learnings_path),
    )?;
    let documents = fill.take(documents, DOCUMENTS_CAP, &document_paths)?;
    let sibling_claims = fill.take(
        sibling_claims,
        SIBLING_CLAIMS_CAP,
        std::slice::from_ref(&claims_path),
    )?;
    let dependencies = fill.take(
        dependencies,
        DEPENDENCIES_CAP,
        std::slice::from_ref(&dependencies_path),
    )?;

    Ok(ContextBundle {
        task,
        epic,
        goal,
        project,
        selected_plan,
        memory,
        documents,
        submissions,
        reviews,
        sessions,
        epic_learnings,
        dependencies,
        sibling_claims,
        truncated: fill.truncated,
        pull_request_required,
        continuation_paths: fill.continuation_paths,
    })
}

impl Store {
    pub async fn get_task_context(
        &self,
        project: &ProjectId,
        task: &TaskId,
        actor: &Actor,
    ) -> Result<ContextBundle, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let bundle = task_context(&mut tx, project, task, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(bundle)
    }
}

#[cfg(test)]
mod tests;
