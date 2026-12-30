use std::sync::Arc;

use super::*;
use crate::model::{
    Actor, ActorKind, Clock, Epic, EpicCreate, EpicId, Goal, GoalCreate, GoalId, Project,
    ProjectCreate, ProjectSettings, Task, TaskCreate, TaskId, TaskStatus, TestClock,
};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{store_options, test_clock};
use uuid::Uuid;

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
}

fn person(clock: &TestClock, kind: ActorKind, label: &str) -> Actor {
    Actor {
        id: crate::model::ActorId::generate(clock.now()),
        kind,
        label: label.to_string(),
        revoked: false,
        created_at: clock.now(),
    }
}

async fn register(store: &Store, actor: &Actor) {
    let inserted = actor.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &inserted).await }))
        .await
        .unwrap();
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = person(&clock, ActorKind::Human, "owner");
    register(&store, &owner).await;
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
    }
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

async fn project(f: &Fixture) -> Project {
    f.store
        .create_project(
            ctx(&f.owner, &f.clock, None),
            ProjectCreate {
                name: "P".to_string(),
                settings: Some(ProjectSettings {
                    memory: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
}

async fn goal(f: &Fixture, project: ProjectId, title: &str) -> Goal {
    f.store
        .create_goal(
            ctx(&f.owner, &f.clock, None),
            project,
            GoalCreate {
                title: title.to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
}

async fn epic(f: &Fixture, project: ProjectId, goal: GoalId, title: &str) -> Epic {
    f.store
        .create_epic(
            ctx(&f.owner, &f.clock, None),
            project,
            goal,
            EpicCreate {
                title: title.to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
}

async fn task(f: &Fixture, project: ProjectId, epic: EpicId, title: &str) -> Task {
    f.store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project,
            epic,
            TaskCreate {
                title: title.to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
}

fn task_link(dependent: TaskId, prerequisite: TaskId) -> DependencyCreate {
    DependencyCreate::Task {
        dependent_id: dependent,
        prerequisite_id: prerequisite,
    }
}

async fn link_tasks(
    f: &Fixture,
    project: ProjectId,
    dependent: TaskId,
    prerequisite: TaskId,
) -> Result<CommandResult<Dependency>, DomainError> {
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project,
            task_link(dependent, prerequisite),
        )
        .await
}

struct Scope {
    project: Project,
    epic: Epic,
    a: Task,
    b: Task,
}

async fn scope(f: &Fixture) -> Scope {
    let project = project(f).await;
    let goal = goal(f, project.id, "G").await;
    let epic = epic(f, project.id, goal.id, "E").await;
    let a = task(f, project.id, epic.id, "a").await;
    let b = task(f, project.id, epic.id, "b").await;
    Scope {
        project,
        epic,
        a,
        b,
    }
}

async fn revision_of(f: &Fixture, table: &str, id: Uuid) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT revision FROM {table} WHERE id = ?1"
    )))
    .bind(id.to_string())
    .fetch_one(f.store.pool())
    .await
    .unwrap()
}

async fn event_count(f: &Fixture) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM events")
        .fetch_one(f.store.pool())
        .await
        .unwrap()
}

// Direct-SQL fixture: no public command can claim until step 009.
async fn seed_active_claim(f: &Fixture, task: TaskId, expires_at: &str) {
    sqlx::query(
        "INSERT INTO claims (id, task_id, actor_id, phase, acquired_at, expires_at, \
             status, task_revision, lease_hash, project_id) VALUES (?1, ?2, ?3, 'execute', ?4, ?5, \
             'active', 1, 'hash', \
             (SELECT project_id FROM tasks WHERE id = ?2))",
    )
    .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind(task.to_string())
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(expires_at)
    .execute(f.store.pool())
    .await
    .unwrap();
}

// Direct-SQL fixture: sessions/submissions get commands in steps 010/011.
async fn seed_pending_submission(f: &Fixture, task: TaskId) {
    let now = format_ts(&f.clock.now());
    let session_id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string();
    let mut tx = f.store.pool().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO sessions (id, task_id, claim_id, actor_id, phase, started_at, \
             ended_at, outcome, summary, failure_reason, document_revision_ids, links) \
             VALUES (?1, ?2, 'claim', ?3, 'execute', ?4, ?4, 'succeeded', '', '', '[]', '[]')",
    )
    .bind(&session_id)
    .bind(task.to_string())
    .bind(f.owner.id.to_string())
    .bind(&now)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO submissions (id, revision, created_at, updated_at, task_id, kind, \
             producer_id, document_revision_ids, session_id, policy, status, \
             created_context_revision) VALUES (?1, 1, ?2, ?2, ?3, 'work', ?4, '[]', ?5, \
             'human', 'pending', 1)",
    )
    .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind(&now)
    .bind(task.to_string())
    .bind(f.owner.id.to_string())
    .bind(&session_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn create_task_dependency_persists_and_bumps_both_endpoints() {
    let f = fixture().await;
    let s = scope(&f).await;
    let created = link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    assert_eq!(created.value.level, DependencyLevel::Task);
    assert_eq!(created.value.revision.value(), 1);
    assert_eq!(created.value.dependent_id, s.a.id.as_uuid());
    assert_eq!(created.value.prerequisite_id, s.b.id.as_uuid());
    assert_eq!(created.value.project_id, s.project.id);
    // dependency.changed plus both endpoint task.changed events.
    assert_eq!(created.events.len(), 3);
    assert_eq!(revision_of(&f, "tasks", s.a.id.as_uuid()).await, 2);
    assert_eq!(revision_of(&f, "tasks", s.b.id.as_uuid()).await, 2);

    let (event_type, affected): (String, String) =
        sqlx::query_as("SELECT type, affected_ids FROM events WHERE type = 'dependency.changed'")
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(event_type, "dependency.changed");
    let affected: Vec<String> = serde_json::from_str(&affected).unwrap();
    assert_eq!(
        affected,
        vec![
            s.a.id.to_string(),
            s.b.id.to_string(),
            s.epic.id.to_string()
        ]
    );
    // Endpoint events name the owning epic (plan/08).
    let endpoint_ids: Vec<String> = sqlx::query_scalar(
        "SELECT affected_ids FROM events WHERE type = 'task.changed' \
             AND command_id = (SELECT command_id FROM events \
                 WHERE type = 'dependency.changed') ORDER BY id",
    )
    .fetch_all(f.store.pool())
    .await
    .unwrap();
    assert_eq!(endpoint_ids.len(), 2);
    for ids in &endpoint_ids {
        let ids: Vec<String> = serde_json::from_str(ids).unwrap();
        assert_eq!(ids, vec![s.epic.id.to_string()]);
    }
}

#[tokio::test]
async fn create_epic_dependency_scopes_events_to_the_goal() {
    let f = fixture().await;
    let project = project(&f).await;
    let g = goal(&f, project.id, "G").await;
    let e1 = epic(&f, project.id, g.id, "e1").await;
    let e2 = epic(&f, project.id, g.id, "e2").await;
    let created = f
        .store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project.id,
            DependencyCreate::Epic {
                dependent_id: e1.id,
                prerequisite_id: e2.id,
            },
        )
        .await
        .unwrap();
    assert_eq!(created.value.level, DependencyLevel::Epic);
    assert_eq!(revision_of(&f, "epics", e1.id.as_uuid()).await, 2);
    assert_eq!(revision_of(&f, "epics", e2.id.as_uuid()).await, 2);
    let affected: String =
        sqlx::query_scalar("SELECT affected_ids FROM events WHERE type = 'dependency.changed'")
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    let affected: Vec<String> = serde_json::from_str(&affected).unwrap();
    assert_eq!(affected[2], g.id.to_string());
    // Endpoint events name the owning goal (plan/08).
    let endpoint_ids: Vec<String> = sqlx::query_scalar(
        "SELECT affected_ids FROM events WHERE type = 'epic.changed' \
             AND command_id = (SELECT command_id FROM events \
                 WHERE type = 'dependency.changed') ORDER BY id",
    )
    .fetch_all(f.store.pool())
    .await
    .unwrap();
    assert_eq!(endpoint_ids.len(), 2);
    for ids in &endpoint_ids {
        let ids: Vec<String> = serde_json::from_str(ids).unwrap();
        assert_eq!(ids, vec![g.id.to_string()]);
    }
}

#[tokio::test]
async fn missing_or_foreign_endpoints_are_not_found() {
    let f = fixture().await;
    let s = scope(&f).await;
    let ghost = TaskId::generate(f.clock.now());
    let err = link_tasks(&f, s.project.id, s.a.id, ghost)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::NotFound));

    let other = f
        .store
        .create_project(
            ctx(&f.owner, &f.clock, None),
            ProjectCreate {
                name: "Other".to_string(),
                settings: Some(ProjectSettings {
                    memory: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    let err = link_tasks(&f, other.id, s.a.id, s.b.id).await.unwrap_err();
    assert!(matches!(err, DomainError::NotFound));
}

#[tokio::test]
async fn duplicate_and_self_links_are_validation_errors() {
    let f = fixture().await;
    let s = scope(&f).await;
    link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    let events_before = event_count(&f).await;
    let err = link_tasks(&f, s.project.id, s.a.id, s.b.id)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "prerequisite_id",
            ..
        }
    ));
    let err = link_tasks(&f, s.project.id, s.a.id, s.a.id)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "prerequisite_id",
            ..
        }
    ));
    // Failed mutations leave revisions and history untouched.
    assert_eq!(revision_of(&f, "tasks", s.a.id.as_uuid()).await, 2);
    assert_eq!(event_count(&f).await, events_before);
}

#[tokio::test]
async fn cycles_are_rejected_inside_the_write_transaction() {
    let f = fixture().await;
    let s = scope(&f).await;
    let c = task(&f, s.project.id, s.epic.id, "c").await;
    link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    link_tasks(&f, s.project.id, s.b.id, c.id).await.unwrap();
    let err = link_tasks(&f, s.project.id, c.id, s.a.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::DependencyCycle));
    let edges: i64 = sqlx::query_scalar("SELECT count(*) FROM task_dependencies")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(edges, 2);
}

#[tokio::test]
async fn agents_add_links_to_accepted_dependents_only() {
    let f = fixture().await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;
    let project = f
        .store
        .create_project(
            ctx(&f.owner, &f.clock, None),
            ProjectCreate {
                name: "P".to_string(),
                settings: Some(ProjectSettings {
                    proposal_gate: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    let g = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, g.id, "E").await;
    let accepted = task(&f, project.id, e.id, "accepted").await;
    let proposed = f
        .store
        .create_task(
            ctx(&agent, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "proposed".to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert_eq!(proposed.status, TaskStatus::Proposed);

    // Proposed dependent: agents rejected, and a proposed prerequisite is fine.
    let err = f
        .store
        .create_dependency(
            ctx(&agent, &f.clock, None),
            project.id,
            task_link(proposed.id, accepted.id),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
    f.store
        .create_dependency(
            ctx(&agent, &f.clock, None),
            project.id,
            task_link(accepted.id, proposed.id),
        )
        .await
        .unwrap();
    // Owners may sequence proposed work.
    let another = task(&f, project.id, e.id, "another").await;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project.id,
            task_link(proposed.id, another.id),
        )
        .await
        .unwrap();

    // A task under a proposed epic is not accepted work either (plan/04).
    let proposed_epic = f
        .store
        .create_epic(
            ctx(&agent, &f.clock, None),
            project.id,
            g.id,
            EpicCreate {
                title: "proposed epic".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value;
    let under_a = task(&f, project.id, proposed_epic.id, "under a").await;
    let under_b = task(&f, project.id, proposed_epic.id, "under b").await;
    let err = f
        .store
        .create_dependency(
            ctx(&agent, &f.clock, None),
            project.id,
            task_link(under_a.id, under_b.id),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project.id,
            task_link(under_a.id, under_b.id),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn active_work_on_the_dependent_blocks_mutations() {
    let f = fixture().await;
    let s = scope(&f).await;
    let expiry = format_ts(&(f.clock.now() + chrono::TimeDelta::minutes(5)));
    seed_active_claim(&f, s.a.id, &expiry).await;
    let err = link_tasks(&f, s.project.id, s.a.id, s.b.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));
    // A claimed prerequisite does not block: the dependent's work is what matters.
    link_tasks(&f, s.project.id, s.b.id, s.a.id).await.unwrap();

    let c = task(&f, s.project.id, s.epic.id, "c").await;
    seed_pending_submission(&f, c.id).await;
    let err = link_tasks(&f, s.project.id, c.id, s.b.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));
}

#[tokio::test]
async fn expired_claims_do_not_block_dependency_mutations() {
    let f = fixture().await;
    let s = scope(&f).await;
    let expiry = format_ts(&f.clock.now());
    seed_active_claim(&f, s.a.id, &expiry).await;
    // Expiration is <= now (plan/04): an exactly-now expiry is inactive.
    link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
}

#[tokio::test]
async fn epic_dependency_mutations_check_descendant_tasks() {
    let f = fixture().await;
    let project = project(&f).await;
    let g = goal(&f, project.id, "G").await;
    let e1 = epic(&f, project.id, g.id, "e1").await;
    let e2 = epic(&f, project.id, g.id, "e2").await;
    let busy = task(&f, project.id, e1.id, "busy").await;
    let expiry = format_ts(&(f.clock.now() + chrono::TimeDelta::minutes(5)));
    seed_active_claim(&f, busy.id, &expiry).await;

    let err = f
        .store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project.id,
            DependencyCreate::Epic {
                dependent_id: e1.id,
                prerequisite_id: e2.id,
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));
    // The prerequisite side may be busy.
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project.id,
            DependencyCreate::Epic {
                dependent_id: e2.id,
                prerequisite_id: e1.id,
            },
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn terminal_dependent_blocks_but_done_prerequisite_is_satisfied() {
    let f = fixture().await;
    let s = scope(&f).await;
    // Direct-SQL fixture: completion commands land in step 006.
    sqlx::query("UPDATE tasks SET status = 'done', phase = 'complete' WHERE id = ?1")
        .bind(s.b.id.to_string())
        .execute(f.store.pool())
        .await
        .unwrap();
    let err = link_tasks(&f, s.project.id, s.b.id, s.a.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::TerminalScope));
    link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
}

#[tokio::test]
async fn terminal_owning_epic_blocks_the_dependent_task() {
    let f = fixture().await;
    let s = scope(&f).await;
    // Direct-SQL fixture: epic completion lands in step 006.
    sqlx::query("UPDATE epics SET status = 'done' WHERE id = ?1")
        .bind(s.epic.id.to_string())
        .execute(f.store.pool())
        .await
        .unwrap();
    let err = link_tasks(&f, s.project.id, s.a.id, s.b.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::TerminalScope));
}

#[tokio::test]
async fn archived_scope_blocks_dependency_mutations() {
    let f = fixture().await;
    let s = scope(&f).await;
    let created = link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    // Direct-SQL fixture: no public command can archive until step 006.
    sqlx::query(
        "UPDATE goals SET archived = 1, archive_actor_id = ?1, \
             archive_reason = 'done', archive_created_at = ?2",
    )
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .execute(f.store.pool())
    .await
    .unwrap();
    let c_err = link_tasks(&f, s.project.id, s.b.id, s.a.id)
        .await
        .unwrap_err();
    assert!(matches!(c_err, DomainError::ArchivedScope));
    let d_err = f
        .store
        .delete_dependency(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project.id,
            created.value.id,
        )
        .await
        .unwrap_err();
    assert!(matches!(d_err, DomainError::ArchivedScope));
}

#[tokio::test]
async fn archived_prerequisite_blocks_new_links_but_stays_removable() {
    let f = fixture().await;
    let s = scope(&f).await;
    let created = link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    // Direct-SQL fixture: completion (006) then archive (006) of the
    // prerequisite only; the dependent and its chain stay live.
    sqlx::query(
        "UPDATE tasks SET status = 'done', phase = 'complete', archived = 1, \
             archive_actor_id = ?1, archive_reason = 'done', archive_created_at = ?2 \
             WHERE id = ?3",
    )
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(s.b.id.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let c = task(&f, s.project.id, s.epic.id, "c").await;
    let err = link_tasks(&f, s.project.id, c.id, s.b.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));

    // The live dependent is never trapped behind an archived prerequisite.
    f.store
        .delete_dependency(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project.id,
            created.value.id,
        )
        .await
        .unwrap();
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM task_dependencies")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn delete_requires_owner_and_matching_revision() {
    let f = fixture().await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;
    let s = scope(&f).await;
    let created = link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    let id = created.value.id;
    let events_before = event_count(&f).await;

    let err = f
        .store
        .delete_dependency(ctx(&agent, &f.clock, Some(1)), s.project.id, id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));
    let err = f
        .store
        .delete_dependency(ctx(&f.owner, &f.clock, None), s.project.id, id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::PreconditionRequired));
    let err = f
        .store
        .delete_dependency(ctx(&f.owner, &f.clock, Some(9)), s.project.id, id)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::RevisionConflict {
            expected: 9,
            actual: 1
        }
    ));
    let err = f
        .store
        .delete_dependency(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project.id,
            DependencyId::generate(f.clock.now()),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::NotFound));
    assert_eq!(event_count(&f).await, events_before);
    assert_eq!(revision_of(&f, "tasks", s.a.id.as_uuid()).await, 2);

    let deleted = f
        .store
        .delete_dependency(ctx(&f.owner, &f.clock, Some(1)), s.project.id, id)
        .await
        .unwrap();
    assert_eq!(deleted.events.len(), 3);
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM task_dependencies")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(remaining, 0);
    assert_eq!(revision_of(&f, "tasks", s.a.id.as_uuid()).await, 3);
    assert_eq!(revision_of(&f, "tasks", s.b.id.as_uuid()).await, 3);
}

#[tokio::test]
async fn deleting_a_link_to_an_archived_prerequisite_freezes_it() {
    let f = fixture().await;
    let s = scope(&f).await;
    let created = link_tasks(&f, s.project.id, s.a.id, s.b.id).await.unwrap();
    // The real step-006 commands build the archived-prerequisite state.
    f.store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(2)), s.project.id, s.b.id)
        .await
        .unwrap();
    f.store
        .archive_task(
            ctx(&f.owner, &f.clock, Some(3)),
            s.project.id,
            s.b.id,
            "done".to_string(),
        )
        .await
        .unwrap();
    assert_eq!(revision_of(&f, "tasks", s.b.id.as_uuid()).await, 4);

    let deleted = f
        .store
        .delete_dependency(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project.id,
            created.value.id,
        )
        .await
        .unwrap();

    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM task_dependencies")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(remaining, 0);
    // The live dependent bumps once; the archived prerequisite stays frozen.
    assert_eq!(revision_of(&f, "tasks", s.a.id.as_uuid()).await, 3);
    assert_eq!(revision_of(&f, "tasks", s.b.id.as_uuid()).await, 4);
    // Exactly dependency.changed plus the dependent's task.changed.
    assert_eq!(deleted.events.len(), 2);
    let mut saw_dependent = false;
    for id in &deleted.events {
        let (kind, resource, affected): (String, String, String) =
            sqlx::query_as("SELECT type, resource_id, affected_ids FROM events WHERE id = ?1")
                .bind(id)
                .fetch_one(f.store.pool())
                .await
                .unwrap();
        // No event names the frozen prerequisite.
        assert_ne!(resource, s.b.id.to_string());
        if kind == "task.changed" {
            assert_eq!(resource, s.a.id.to_string());
            saw_dependent = true;
        } else {
            assert_eq!(kind, "dependency.changed");
            // Payload references stay addressable even after archive (plan/08).
            let affected: Vec<String> = serde_json::from_str(&affected).unwrap();
            assert_eq!(
                affected,
                vec![
                    s.a.id.to_string(),
                    s.b.id.to_string(),
                    s.epic.id.to_string()
                ]
            );
        }
    }
    assert!(saw_dependent);
}

#[tokio::test]
async fn deleting_a_link_to_an_archived_prerequisite_epic_freezes_it() {
    let f = fixture().await;
    let project = project(&f).await;
    let g = goal(&f, project.id, "G").await;
    let dependent = epic(&f, project.id, g.id, "dependent").await;
    let prerequisite = epic(&f, project.id, g.id, "prerequisite").await;
    // The dependent keeps an open task so the post-delete cascade cannot
    // complete it.
    task(&f, project.id, dependent.id, "keeps dependent open").await;
    let finish = task(&f, project.id, prerequisite.id, "finishes prerequisite").await;
    let link = f
        .store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            project.id,
            DependencyCreate::Epic {
                dependent_id: dependent.id,
                prerequisite_id: prerequisite.id,
            },
        )
        .await
        .unwrap()
        .value;
    // Completing the last task cascades the prerequisite epic to done.
    f.store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(1)), project.id, finish.id)
        .await
        .unwrap();
    let (status, revision): (String, i64) =
        sqlx::query_as("SELECT status, revision FROM epics WHERE id = ?1")
            .bind(prerequisite.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(status, "done");
    assert_eq!(revision, 3);
    f.store
        .archive_epic(
            ctx(&f.owner, &f.clock, Some(3)),
            project.id,
            prerequisite.id,
            "done".to_string(),
        )
        .await
        .unwrap();

    let deleted = f
        .store
        .delete_dependency(
            ctx(&f.owner, &f.clock, Some(link.revision.value())),
            project.id,
            link.id,
        )
        .await
        .unwrap();

    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM epic_dependencies")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(remaining, 0);
    assert_eq!(revision_of(&f, "epics", dependent.id.as_uuid()).await, 3);
    assert_eq!(revision_of(&f, "epics", prerequisite.id.as_uuid()).await, 4);
    assert_eq!(deleted.events.len(), 2);
    let mut saw_dependent = false;
    for id in &deleted.events {
        let (kind, resource, affected): (String, String, String) =
            sqlx::query_as("SELECT type, resource_id, affected_ids FROM events WHERE id = ?1")
                .bind(id)
                .fetch_one(f.store.pool())
                .await
                .unwrap();
        assert_ne!(resource, prerequisite.id.to_string());
        if kind == "epic.changed" {
            assert_eq!(resource, dependent.id.to_string());
            saw_dependent = true;
        } else {
            assert_eq!(kind, "dependency.changed");
            let affected: Vec<String> = serde_json::from_str(&affected).unwrap();
            assert_eq!(
                affected,
                vec![
                    dependent.id.to_string(),
                    prerequisite.id.to_string(),
                    g.id.to_string()
                ]
            );
        }
    }
    assert!(saw_dependent);
    let status: String = sqlx::query_scalar("SELECT status FROM epics WHERE id = ?1")
        .bind(dependent.id.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(status, "open");
}

#[tokio::test]
async fn create_ignores_expected_revision_like_other_creates() {
    let f = fixture().await;
    let s = scope(&f).await;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, Some(99)),
            s.project.id,
            task_link(s.a.id, s.b.id),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn deleting_the_last_unmet_epic_dependency_completes_the_dependent() {
    let f = fixture().await;
    let s = scope(&f).await;
    let goal_id = s.epic.goal_id;
    let prereq = epic(&f, s.project.id, goal_id, "Prereq").await;
    task(&f, s.project.id, prereq.id, "keeps prereq open").await;
    let link = f
        .store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            s.project.id,
            DependencyCreate::Epic {
                dependent_id: s.epic.id,
                prerequisite_id: prereq.id,
            },
        )
        .await
        .unwrap()
        .value;
    for t in [&s.a, &s.b] {
        f.store
            .complete_task_for_test(ctx(&f.owner, &f.clock, Some(1)), s.project.id, t.id)
            .await
            .unwrap();
    }
    // All tasks done, still gated by the unmet epic prerequisite.
    let status: String = sqlx::query_scalar("SELECT status FROM epics WHERE id = ?1")
        .bind(s.epic.id.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(status, "open");

    let deleted = f
        .store
        .delete_dependency(
            ctx(&f.owner, &f.clock, Some(link.revision.value())),
            s.project.id,
            link.id,
        )
        .await
        .unwrap();
    // The cascade reuses the endpoint bump: done, one epic.changed for the
    // dependent, final revision on row and event.
    let (status, revision): (String, i64) =
        sqlx::query_as("SELECT status, revision FROM epics WHERE id = ?1")
            .bind(s.epic.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(status, "done");
    let mut dependent_events = Vec::new();
    for id in &deleted.events {
        let (kind, resource, event_revision): (String, String, i64) =
            sqlx::query_as("SELECT type, resource_id, resource_revision FROM events WHERE id = ?1")
                .bind(id)
                .fetch_one(f.store.pool())
                .await
                .unwrap();
        if kind == "epic.changed" && resource == s.epic.id.to_string() {
            dependent_events.push(event_revision);
        }
    }
    assert_eq!(dependent_events, vec![revision]);
}

#[tokio::test]
async fn reachability_rejects_exactly_the_links_that_close_a_loop() {
    let f = fixture().await;
    let s = scope(&f).await;
    let mut tasks = vec![s.a.id, s.b.id];
    for title in ["c", "d", "e", "f"] {
        tasks.push(task(&f, s.project.id, s.epic.id, title).await.id);
    }
    let [a, b, c, d, e, g] = tasks[..] else {
        unreachable!()
    };
    let link = |dependent, prerequisite| link_tasks(&f, s.project.id, dependent, prerequisite);

    // Two-node loop.
    link(a, b).await.unwrap();
    assert!(matches!(
        link(b, a).await,
        Err(DomainError::DependencyCycle)
    ));
    // Diamond a → b → d, a → c → d: two paths, no loop until d → a.
    link(a, c).await.unwrap();
    link(b, d).await.unwrap();
    link(c, d).await.unwrap();
    assert!(matches!(
        link(d, a).await,
        Err(DomainError::DependencyCycle)
    ));
    // A separate component never interacts; joining it extends the chain.
    link(e, g).await.unwrap();
    link(g, a).await.unwrap();
    assert!(matches!(
        link(d, e).await,
        Err(DomainError::DependencyCycle)
    ));
    link(e, d).await.unwrap();

    // Epic links walk their own table.
    let goal = goal(&f, s.project.id, "G2").await;
    let first = epic(&f, s.project.id, goal.id, "E1").await;
    let second = epic(&f, s.project.id, goal.id, "E2").await;
    let link_epics = |dependent: EpicId, prerequisite: EpicId| {
        f.store.create_dependency(
            ctx(&f.owner, &f.clock, None),
            s.project.id,
            DependencyCreate::Epic {
                dependent_id: dependent,
                prerequisite_id: prerequisite,
            },
        )
    };
    link_epics(first.id, second.id).await.unwrap();
    assert!(matches!(
        link_epics(second.id, first.id).await,
        Err(DomainError::DependencyCycle)
    ));
}
