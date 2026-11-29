mod measure;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

pub use measure::CONTEXT_BUDGET_BYTES;
use measure::{BudgetFill, mandatory_json, measured};

use super::hierarchy::{goal_row, project_row};
use super::submissions::{review_from_row, submission_from_row};
use super::views::{EpicView, TaskView, epic_view_in, task_view_in};
use crate::commands::{revision_from_row, revision_row};
use crate::error::DomainError;
use crate::model::{
    Actor, ActorId, Claim, ClaimPhase, Dependency, DependencyLevel, DocumentRevision,
    DocumentRevisionId, Goal, Project, ProjectId, Review, Session, SessionOutcome, Submission,
    TaskId,
};
use crate::queries::claims::claim_from_row;
use crate::queries::graph::dependency_from_row;
use crate::storage::rows::{format_ts, parse_ts, parse_uuid};
use crate::storage::{StorageError, Store};

// Contract caps per ContextBundle section; queries fetch cap+1 to detect more rows.
const DOCUMENTS_CAP: usize = 100;
const RECENT_CAP: usize = 20;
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
    pub documents: Vec<DocumentRevision>,
    pub submissions: Vec<Submission>,
    pub reviews: Vec<Review>,
    pub sessions: Vec<Session>,
    pub dependencies: Vec<Dependency>,
    pub sibling_claims: Vec<Claim>,
    pub truncated: bool,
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

    // Latest committed revisions of project- and epic-owned documents, newest
    // revision first. A metadata pass bounds body I/O to roughly one budget:
    // characters lower-bound serialized bytes, so once the running total
    // passes the whole budget that candidate cannot fit and later ones never
    // will — it is still fetched so BudgetFill records the cut.
    let candidate_rows = sqlx::query(
        "SELECT dr.id, LENGTH(dr.body) AS body_chars \
         FROM documents d JOIN document_revisions dr ON dr.id = d.latest_revision_id \
         WHERE d.project_id = ?1 AND ((d.owner_kind = 'project' AND d.owner_id = ?1) \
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
         summary, failure_reason, document_revision_ids, links \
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
        documents,
        sessions,
        submissions,
        reviews,
        sibling_claims,
        dependencies,
    )
}

#[expect(clippy::too_many_arguments)]
fn assemble(
    task: TaskView,
    epic: EpicView,
    goal: Goal,
    project: Project,
    selected_plan: Vec<DocumentRevision>,
    documents: Vec<DocumentRevision>,
    sessions: Vec<Session>,
    submissions: Vec<Submission>,
    reviews: Vec<Review>,
    sibling_claims: Vec<Claim>,
    dependencies: Vec<Dependency>,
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

    let mut mandatory = measured(&mandatory_json(&task, &epic, &goal, &project))?;
    for revision in &selected_plan {
        mandatory += measured(revision)? + 1;
    }
    if mandatory > CONTEXT_BUDGET_BYTES {
        // Only the selected plan can push mandatory content past the budget
        // (entity field limits sum well below it); return the plan's metadata
        // path rather than silently dropping it (plan/05).
        let continuation = task
            .selected_plan_revision_ids
            .first()
            .map(|id| format!("{prefix}/document-revisions/{id}"))
            .ok_or_else(|| {
                StorageError::Corrupt("context: mandatory fields alone exceed the budget".into())
            })?;
        return Err(DomainError::ContextTooLarge { continuation });
    }

    // Reserve worst-case continuation bytes so emitting paths never overflows.
    let reserve: usize = [
        &sessions_path,
        &submissions_path,
        &document_paths[0],
        &document_paths[1],
        &claims_path,
        &dependencies_path,
    ]
    .iter()
    .map(|path| path.len() + 3)
    .sum();
    // Sections that would cut if no item fits, with the paths they would emit.
    let cut_sections: [(bool, &[String]); 6] = [
        (!sessions.is_empty(), std::slice::from_ref(&sessions_path)),
        (!reviews.is_empty(), std::slice::from_ref(&submissions_path)),
        (
            !submissions.is_empty(),
            std::slice::from_ref(&submissions_path),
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
        // when even that overflows, only the selected plan can have pushed
        // mandatory into this window (plan/05).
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
                let continuation = task
                    .selected_plan_revision_ids
                    .first()
                    .map(|id| format!("{prefix}/document-revisions/{id}"))
                    .ok_or_else(|| {
                        StorageError::Corrupt(
                            "context: mandatory fields alone exceed the budget".into(),
                        )
                    })?;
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
        documents,
        submissions,
        reviews,
        sessions,
        dependencies,
        sibling_claims,
        truncated: fill.truncated,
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
mod tests {
    use std::sync::Arc;

    use chrono::TimeDelta;

    use uuid::Uuid;

    use super::*;
    use crate::commands::CommandContext;
    use crate::model::{
        Actor, ActorKind, Clock, DependencyCreate, Document, DocumentCreate, DocumentKind,
        DocumentOwner, EpicCreate, EpicId, GoalCreate, ProjectCreate, SelectPlanInput, TaskCreate,
        TestClock,
    };
    use crate::storage::open;
    use crate::storage::rows::insert_actor;
    use crate::storage::testing::{seed_claim, seed_submission, store_options, test_clock};

    struct Fixture {
        _dir: tempfile::TempDir,
        clock: Arc<TestClock>,
        store: Store,
        owner: Actor,
        project: ProjectId,
        epic: EpicId,
        task: TaskId,
        sibling: TaskId,
        stale: TaskId,
    }

    fn ctx(actor: &Actor, clock: &TestClock, expected_revision: Option<i64>) -> CommandContext {
        CommandContext {
            actor: actor.clone(),
            command_id: crate::model::CommandId::generate(clock.now()),
            idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
            request_hash: Some("test-request".into()),
            expected_revision,
        }
    }

    async fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let clock = test_clock();
        let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
            .await
            .unwrap();
        let owner = Actor {
            id: crate::model::ActorId::generate(clock.now()),
            kind: ActorKind::Human,
            label: "owner".into(),
            revoked: false,
            created_at: clock.now(),
        };
        let registered = owner.clone();
        store
            .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &registered).await }))
            .await
            .unwrap();
        let project = store
            .create_project(
                ctx(&owner, &clock, None),
                ProjectCreate {
                    name: "P".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .value
            .id;
        let goal = store
            .create_goal(
                ctx(&owner, &clock, None),
                project,
                GoalCreate {
                    title: "G".into(),
                    description: None,
                },
            )
            .await
            .unwrap()
            .value
            .id;
        clock.advance(TimeDelta::milliseconds(2));
        let epic = store
            .create_epic(
                ctx(&owner, &clock, None),
                project,
                goal,
                EpicCreate {
                    title: "E".into(),
                    description: None,
                },
            )
            .await
            .unwrap()
            .value
            .id;
        let mut tasks = Vec::new();
        for title in ["T1", "T2", "T3"] {
            clock.advance(TimeDelta::milliseconds(2));
            tasks.push(
                store
                    .create_task(
                        ctx(&owner, &clock, None),
                        project,
                        epic,
                        TaskCreate {
                            title: title.into(),
                            type_key: "code".into(),
                            planning_required: Some(true),
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap()
                    .value
                    .id,
            );
        }
        let stale = tasks.pop().unwrap();
        let sibling = tasks.pop().unwrap();
        let task = tasks.pop().unwrap();
        Fixture {
            _dir: dir,
            clock,
            store,
            owner,
            project,
            epic,
            task,
            sibling,
            stale,
        }
    }

    async fn create_document(
        f: &Fixture,
        owner: DocumentOwner,
        kind: DocumentKind,
        body: &str,
    ) -> Document {
        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .create_document(
                ctx(&f.owner, &f.clock, None),
                f.project,
                DocumentCreate {
                    owner,
                    kind,
                    title: format!("{} doc", kind.as_str()),
                    body: body.into(),
                    links: Vec::new(),
                },
                "doc-hash",
            )
            .await
            .unwrap()
            .into_inner()
    }

    #[tokio::test]
    async fn context_assembles_every_section_from_one_snapshot() {
        let f = fixture().await;

        // Pinned plan: select the first revision, then move the latest on.
        let plan = create_document(&f, DocumentOwner::Task(f.task), DocumentKind::Plan, "v1").await;
        let pinned = plan.latest_revision_id.as_uuid();
        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .create_document_revision(
                ctx(&f.owner, &f.clock, Some(1)),
                f.project,
                plan.id,
                crate::model::RevisionCreate {
                    body: "v2".into(),
                    links: Vec::new(),
                },
                "rev-hash",
            )
            .await
            .unwrap();
        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .select_task_plan(
                ctx(&f.owner, &f.clock, Some(1)),
                f.project,
                f.task,
                SelectPlanInput {
                    document_revision_id: pinned,
                },
            )
            .await
            .unwrap();

        // Scoped documents: project- and this-epic-owned only.
        let brief = create_document(
            &f,
            DocumentOwner::Project(f.project),
            DocumentKind::Brief,
            "b",
        )
        .await;
        let note = create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;

        // Seeded history rows: one submission (with its session) and a review.
        let now_text = format_ts(&f.clock.now());
        let submission =
            seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
        sqlx::query(
            "INSERT INTO reviews (id, submission_id, actor_id, decision, reason, created_at) \
             VALUES (?1, ?2, ?3, 'approve', 'fine', ?4)",
        )
        .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
        .bind(&submission)
        .bind(f.owner.id.to_string())
        .bind(&now_text)
        .execute(f.store.pool())
        .await
        .unwrap();

        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .create_dependency(
                ctx(&f.owner, &f.clock, None),
                f.project,
                DependencyCreate::Task {
                    dependent_id: f.task,
                    prerequisite_id: f.sibling,
                },
            )
            .await
            .unwrap();

        // Sibling awareness: one live claim, one expired, one on the task itself.
        let live_until = format_ts(&(f.clock.now() + TimeDelta::seconds(300)));
        let lapsed = format_ts(&(f.clock.now() - TimeDelta::seconds(1)));
        let live = seed_claim(
            f.store.pool(),
            f.sibling,
            f.owner.id,
            "execute",
            "active",
            &now_text,
            &live_until,
        )
        .await;
        seed_claim(
            f.store.pool(),
            f.stale,
            f.owner.id,
            "plan",
            "active",
            &now_text,
            &lapsed,
        )
        .await;
        seed_claim(
            f.store.pool(),
            f.task,
            f.owner.id,
            "execute",
            "active",
            &now_text,
            &live_until,
        )
        .await;

        let bundle = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap();

        assert_eq!(bundle.task.task.id, f.task);
        assert_eq!(bundle.epic.epic.id, f.epic);
        assert_eq!(bundle.task.selected_plan_revision_ids, vec![pinned]);
        assert_eq!(bundle.selected_plan.len(), 1);
        assert_eq!(bundle.selected_plan[0].body, "v1");
        let document_ids: Vec<Uuid> = bundle
            .documents
            .iter()
            .map(|revision| revision.document_id.as_uuid())
            .collect();
        assert_eq!(document_ids, vec![note.id.as_uuid(), brief.id.as_uuid()]);
        assert_eq!(bundle.submissions.len(), 1);
        assert_eq!(bundle.reviews.len(), 1);
        assert_eq!(bundle.reviews[0].reason, "fine");
        assert_eq!(bundle.sessions.len(), 1);
        assert_eq!(bundle.sibling_claims.len(), 1);
        assert_eq!(bundle.sibling_claims[0].id.to_string(), live);
        assert_eq!(bundle.dependencies.len(), 1);
        assert_eq!(bundle.dependencies[0].level, DependencyLevel::Task);
        assert!(!bundle.truncated);
        assert!(bundle.continuation_paths.is_empty());
    }

    #[tokio::test]
    async fn context_truncates_by_bytes_with_continuation_paths() {
        let f = fixture().await;
        for _ in 0..5 {
            create_document(
                &f,
                DocumentOwner::Epic(f.epic),
                DocumentKind::Note,
                &"x".repeat(60_000),
            )
            .await;
        }

        let bundle = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap();
        assert!(bundle.truncated);
        assert_eq!(bundle.documents.len(), 4, "budget keeps the newest four");
        assert_eq!(
            bundle.continuation_paths,
            vec![
                format!(
                    "/api/v1/projects/{}/documents?owner_kind=project&owner_id={}",
                    f.project, f.project
                ),
                format!(
                    "/api/v1/projects/{}/documents?owner_kind=epic&owner_id={}",
                    f.project, f.epic
                ),
            ]
        );
    }

    #[tokio::test]
    async fn context_rejects_unknown_task_and_oversized_mandatory_plan() {
        let f = fixture().await;
        let unknown = TaskId::generate(f.clock.now());
        assert!(matches!(
            f.store
                .get_task_context(&f.project, &unknown, &f.owner)
                .await,
            Err(DomainError::NotFound)
        ));

        // 65,536 four-byte characters: the plan alone fills the 256 KiB budget.
        let plan = create_document(
            &f,
            DocumentOwner::Task(f.task),
            DocumentKind::Plan,
            &"\u{1F4A5}".repeat(65_536),
        )
        .await;
        let revision = plan.latest_revision_id.as_uuid();
        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .select_task_plan(
                ctx(&f.owner, &f.clock, Some(1)),
                f.project,
                f.task,
                SelectPlanInput {
                    document_revision_id: revision,
                },
            )
            .await
            .unwrap();

        let err = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap_err();
        match err {
            DomainError::ContextTooLarge { continuation } => {
                assert_eq!(
                    continuation,
                    format!(
                        "/api/v1/projects/{}/document-revisions/{revision}",
                        f.project
                    )
                );
            }
            other => panic!("expected ContextTooLarge, got {other:?}"),
        }
    }

    // Selects a plan revision sized to leave roughly `gap` budget bytes after
    // mandatory content: a baseline bundle pins the exact size because a
    // four-byte body character grows mandatory by four bytes.
    async fn resize_selected_plan_to_gap(f: &Fixture, gap: usize) -> Uuid {
        let plan = create_document(f, DocumentOwner::Task(f.task), DocumentKind::Plan, "p").await;
        let first = plan.latest_revision_id.as_uuid();
        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .select_task_plan(
                ctx(&f.owner, &f.clock, Some(1)),
                f.project,
                f.task,
                SelectPlanInput {
                    document_revision_id: first,
                },
            )
            .await
            .unwrap();
        let baseline = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap();
        let mandatory_of = |bundle: &ContextBundle| -> usize {
            let mut total = measured(&mandatory_json(
                &bundle.task,
                &bundle.epic,
                &bundle.goal,
                &bundle.project,
            ))
            .unwrap();
            for plan_revision in &bundle.selected_plan {
                total += measured(plan_revision).unwrap() + 1;
            }
            total
        };
        let baseline_mandatory = mandatory_of(&baseline);
        let chars = (CONTEXT_BUDGET_BYTES - gap).saturating_sub(baseline_mandatory) / 4;
        f.clock.advance(TimeDelta::milliseconds(2));
        let second = f
            .store
            .create_document_revision(
                ctx(&f.owner, &f.clock, Some(1)),
                f.project,
                plan.id,
                crate::model::RevisionCreate {
                    body: "\u{1F4A5}".repeat(chars),
                    links: Vec::new(),
                },
                "resize-hash",
            )
            .await
            .unwrap()
            .into_inner();
        let task_revision: i64 = sqlx::query_scalar("SELECT revision FROM tasks WHERE id = ?1")
            .bind(f.task.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
        f.clock.advance(TimeDelta::milliseconds(2));
        f.store
            .select_task_plan(
                ctx(&f.owner, &f.clock, Some(task_revision)),
                f.project,
                f.task,
                SelectPlanInput {
                    document_revision_id: second.id.as_uuid(),
                },
            )
            .await
            .unwrap();
        second.id.as_uuid()
    }

    #[tokio::test]
    async fn context_saturation_window_fails_closed_when_paths_cannot_fit() {
        let f = fixture().await;
        // Cut paths for sessions, submissions and both document owners
        // outsize a ~300-byte gap below the budget.
        let now_text = format_ts(&f.clock.now());
        seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
        create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
        let revision = resize_selected_plan_to_gap(&f, 300).await;

        let err = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap_err();
        match err {
            DomainError::ContextTooLarge { continuation } => {
                assert_eq!(
                    continuation,
                    format!(
                        "/api/v1/projects/{}/document-revisions/{revision}",
                        f.project
                    )
                );
            }
            other => panic!("expected ContextTooLarge, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn context_saturation_window_without_optional_content_stays_untruncated() {
        let f = fixture().await;
        resize_selected_plan_to_gap(&f, 300).await;
        let bundle = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap();
        assert!(!bundle.truncated);
        assert!(bundle.continuation_paths.is_empty());
    }

    #[tokio::test]
    async fn context_saturation_window_charges_exact_path_bytes() {
        let f = fixture().await;
        let now_text = format_ts(&f.clock.now());
        seed_submission(f.store.pool(), f.task, f.owner.id, "accepted", &now_text).await;
        create_document(&f, DocumentOwner::Epic(f.epic), DocumentKind::Note, "n").await;
        let revision = resize_selected_plan_to_gap(&f, 550).await;

        let bundle = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap();
        assert_eq!(bundle.selected_plan[0].id.as_uuid(), revision);
        assert!(bundle.truncated);
        assert!(bundle.sessions.is_empty());
        assert!(bundle.submissions.is_empty());
        assert!(bundle.documents.is_empty());
        let prefix = format!("/api/v1/projects/{}", f.project);
        assert_eq!(
            bundle.continuation_paths,
            vec![
                format!("{prefix}/tasks/{}/sessions", f.task),
                format!("{prefix}/submissions?task_id={}", f.task),
                format!(
                    "{prefix}/documents?owner_kind=project&owner_id={}",
                    f.project
                ),
                format!("{prefix}/documents?owner_kind=epic&owner_id={}", f.epic),
            ]
        );
        let mut mandatory = measured(&mandatory_json(
            &bundle.task,
            &bundle.epic,
            &bundle.goal,
            &bundle.project,
        ))
        .unwrap();
        for plan_revision in &bundle.selected_plan {
            mandatory += measured(plan_revision).unwrap() + 1;
        }
        let paths_cost: usize = bundle
            .continuation_paths
            .iter()
            .map(|path| path.len() + 2)
            .sum::<usize>()
            + bundle.continuation_paths.len()
            - 1;
        assert!(
            mandatory + paths_cost <= CONTEXT_BUDGET_BYTES,
            "wire budget invariant"
        );
    }

    #[tokio::test]
    async fn context_and_its_views_come_from_the_callers_snapshot() {
        let f = fixture().await;
        let before = f
            .store
            .task_view(&f.project, &f.task, &f.owner)
            .await
            .unwrap();
        let mut tx = f.store.read_transaction().await.unwrap();
        // The first read pins the WAL snapshot.
        sqlx::query("SELECT count(*) FROM tasks")
            .fetch_one(&mut *tx)
            .await
            .unwrap();

        f.store
            .block_task(
                ctx(&f.owner, &f.clock, Some(before.task.revision.value())),
                f.project,
                f.task,
                "lands after the snapshot".into(),
            )
            .await
            .unwrap();

        let bundle = task_context(&mut tx, &f.project, &f.task, &f.owner, f.clock.now())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(bundle.task.task.revision, before.task.revision);
        assert!(bundle.task.task.block.is_none());
        assert_eq!(bundle.task.eligibility, before.eligibility);

        let after = f
            .store
            .get_task_context(&f.project, &f.task, &f.owner)
            .await
            .unwrap();
        assert!(after.task.task.block.is_some());
        assert_ne!(after.task.eligibility, before.eligibility);
    }
}
