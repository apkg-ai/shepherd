use std::sync::Arc;

use super::*;
use crate::commands::CommandContext;
use crate::model::Clock;
use crate::model::{
    ActorId, ActorKind, CommandId, DependencyCreate, EpicCreate, GoalCreate, ProjectCreate,
    ProjectSettings, TaskCreate, TestClock,
};
use crate::storage::open;
use crate::storage::rows::{format_ts as ts_text, insert_actor};
use crate::storage::testing::{store_options, test_clock};
use crate::workflow::eligibility::GateCode;

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
    project: ProjectId,
    goal: GoalId,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let clock = test_clock();
    let store = open(store_options(dir.path(), "shepherd.db", clock.clone()))
        .await
        .unwrap();
    let owner = Actor {
        id: ActorId::generate(clock.now()),
        kind: ActorKind::Human,
        label: "owner".to_string(),
        revoked: false,
        created_at: clock.now(),
    };
    let inserted = owner.clone();
    store
        .command_transaction(|tx| Box::pin(async move { insert_actor(tx, &inserted).await }))
        .await
        .unwrap();
    let project = store
        .create_project(
            ctx(&owner, &clock),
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
        .id;
    let goal = store
        .create_goal(
            ctx(&owner, &clock),
            project,
            GoalCreate {
                title: "G".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
        project,
        goal,
    }
}

fn ctx(actor: &Actor, clock: &TestClock) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        command_id: CommandId::generate(clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: None,
    }
}

async fn epic(f: &Fixture, title: &str) -> EpicId {
    f.clock.advance(chrono::TimeDelta::milliseconds(2));
    f.store
        .create_epic(
            ctx(&f.owner, &f.clock),
            f.project,
            f.goal,
            EpicCreate {
                title: title.to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id
}

async fn task(f: &Fixture, epic: EpicId, title: &str) -> TaskId {
    f.clock.advance(chrono::TimeDelta::milliseconds(2));
    f.store
        .create_task(
            ctx(&f.owner, &f.clock),
            f.project,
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
        .id
}

#[tokio::test]
async fn goal_graph_returns_scoped_nodes_edges_counts_and_eligibility() {
    let f = fixture().await;
    let first = epic(&f, "first").await;
    let second = epic(&f, "second").await;
    task(&f, first, "t").await;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock),
            f.project,
            DependencyCreate::Epic {
                dependent_id: second,
                prerequisite_id: first,
            },
        )
        .await
        .unwrap();
    // A second goal's epic stays out of scope.
    let other_goal = f
        .store
        .create_goal(
            ctx(&f.owner, &f.clock),
            f.project,
            GoalCreate {
                title: "Other".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .value
        .id;
    f.store
        .create_epic(
            ctx(&f.owner, &f.clock),
            f.project,
            other_goal,
            EpicCreate {
                title: "foreign".to_string(),
                description: None,
            },
        )
        .await
        .unwrap();

    let graph = f
        .store
        .get_goal_graph(&f.owner, &f.project, &f.goal)
        .await
        .unwrap();
    assert_eq!(graph.level, DependencyLevel::Epic);
    assert_eq!(graph.scope_id, f.goal.as_uuid());
    assert_eq!(
        graph.nodes.iter().map(|node| node.id).collect::<Vec<_>>(),
        vec![first.as_uuid(), second.as_uuid()]
    );
    assert_eq!(graph.nodes[0].counts.total, 1);
    assert_eq!(graph.nodes[0].status, EntityStatus::Open);
    assert!(graph.nodes[0].eligibility.can_execute);
    // The dependent waits on its prerequisite.
    assert!(!graph.nodes[1].eligibility.can_execute);
    assert!(graph.nodes[1].eligibility.can_plan);
    assert_eq!(graph.dependencies.len(), 1);
    assert_eq!(graph.dependencies[0].dependent_id, second.as_uuid());
    assert_eq!(graph.dependencies[0].prerequisite_id, first.as_uuid());
}

#[tokio::test]
async fn epic_graph_returns_task_nodes_with_zero_counts() {
    let f = fixture().await;
    let owner_epic = epic(&f, "E").await;
    let a = task(&f, owner_epic, "a").await;
    let b = task(&f, owner_epic, "b").await;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock),
            f.project,
            DependencyCreate::Task {
                dependent_id: b,
                prerequisite_id: a,
            },
        )
        .await
        .unwrap();
    let graph = f
        .store
        .get_epic_graph(&f.owner, &f.project, &owner_epic)
        .await
        .unwrap();
    assert_eq!(graph.level, DependencyLevel::Task);
    assert_eq!(graph.scope_id, owner_epic.as_uuid());
    assert_eq!(
        graph.nodes.iter().map(|node| node.id).collect::<Vec<_>>(),
        vec![a.as_uuid(), b.as_uuid()]
    );
    assert!(graph.nodes.iter().all(|node| node.counts == Counts::ZERO));
    assert_eq!(graph.dependencies.len(), 1);
}

#[tokio::test]
async fn graphs_include_archived_nodes_with_their_gate() {
    let f = fixture().await;
    let live = epic(&f, "live").await;
    let archived = epic(&f, "archived").await;
    // Direct-SQL fixture: no public command can archive until step 006.
    // plan/03 requires terminal before archive, so the epic is completed too.
    sqlx::query(
        "UPDATE epics SET status = 'done', archived = 1, archive_actor_id = ?1, \
             archive_reason = 'shelved', archive_created_at = ?2 WHERE id = ?3",
    )
    .bind(f.owner.id.to_string())
    .bind(ts_text(&f.clock.now()))
    .bind(archived.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let graph = f
        .store
        .get_goal_graph(&f.owner, &f.project, &f.goal)
        .await
        .unwrap();
    assert_eq!(
        graph.nodes.iter().map(|node| node.id).collect::<Vec<_>>(),
        vec![live.as_uuid(), archived.as_uuid()]
    );
    let archived_node = &graph.nodes[1];
    assert!(!archived_node.eligibility.can_plan);
    assert_eq!(
        archived_node.eligibility.reasons[0].code,
        GateCode::Archived
    );
    assert!(archived_node.eligibility.allowed_actions.is_empty());
}

#[tokio::test]
async fn graph_too_large_is_all_or_nothing() {
    let f = fixture().await;
    let big = epic(&f, "big").await;
    let now = ts_text(&f.clock.now());
    let mut tx = f.store.pool().begin().await.unwrap();
    // Direct-SQL fixture: the state is ordinary create_task output; raw SQL
    // exists only for scale — 2001 command transactions would dominate the test.
    for _ in 0..(GRAPH_MAX_NODES + 1) {
        sqlx::query(
            "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, \
                 epic_id, title, description, type_key, status, phase, planning_required, \
                 plan_review, work_review, archived, attempt_count) \
                 VALUES (?1, 1, ?2, ?2, ?3, ?4, 'x', '', 'code', 'open', 'execution', 0, \
                 'none', 'none', 0, 0)",
        )
        .bind(TaskId::generate(f.clock.now()).to_string())
        .bind(&now)
        .bind(f.project.to_string())
        .bind(big.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let err = f
        .store
        .get_epic_graph(&f.owner, &f.project, &big)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::GraphTooLarge {
            nodes,
            dependencies: 0
        } if nodes == GRAPH_MAX_NODES + 1
    ));
}

#[tokio::test]
async fn missing_scopes_are_not_found() {
    let f = fixture().await;
    let err = f
        .store
        .get_goal_graph(&f.owner, &f.project, &GoalId::generate(f.clock.now()))
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::NotFound));
    let err = f
        .store
        .get_epic_graph(&f.owner, &f.project, &EpicId::generate(f.clock.now()))
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::NotFound));
    let err = f
        .store
        .list_dependencies(
            &ProjectId::generate(f.clock.now()),
            &DependencyListFilters::default(),
            &ListParams::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::NotFound));

    // An unknown scope — or one of the wrong kind for the level — is 404,
    // never an empty page.
    for filters in [
        DependencyListFilters {
            level: Some(DependencyLevel::Task),
            scope_id: Some(EpicId::generate(f.clock.now()).as_uuid()),
        },
        DependencyListFilters {
            level: Some(DependencyLevel::Task),
            scope_id: Some(f.goal.as_uuid()),
        },
        DependencyListFilters {
            level: Some(DependencyLevel::Epic),
            scope_id: Some(GoalId::generate(f.clock.now()).as_uuid()),
        },
        DependencyListFilters {
            level: None,
            scope_id: Some(TaskId::generate(f.clock.now()).as_uuid()),
        },
    ] {
        let err = f
            .store
            .list_dependencies(&f.project, &filters, &ListParams::default())
            .await
            .unwrap_err();
        assert!(matches!(err, DomainError::NotFound));
    }
    // A known scope with no matching rows is an empty page, not 404.
    let page = f
        .store
        .list_dependencies(
            &f.project,
            &DependencyListFilters {
                level: None,
                scope_id: Some(f.goal.as_uuid()),
            },
            &ListParams::default(),
        )
        .await
        .unwrap();
    assert!(page.items.is_empty());
}

#[tokio::test]
async fn list_dependencies_pages_and_filters_across_both_tables() {
    let f = fixture().await;
    let first = epic(&f, "first").await;
    let second = epic(&f, "second").await;
    let a = task(&f, first, "a").await;
    let b = task(&f, first, "b").await;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock),
            f.project,
            DependencyCreate::Epic {
                dependent_id: second,
                prerequisite_id: first,
            },
        )
        .await
        .unwrap();
    f.clock.advance(chrono::TimeDelta::milliseconds(2));
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock),
            f.project,
            DependencyCreate::Task {
                dependent_id: b,
                prerequisite_id: a,
            },
        )
        .await
        .unwrap();

    let all = f
        .store
        .list_dependencies(
            &f.project,
            &DependencyListFilters::default(),
            &ListParams::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        all.items.iter().map(|d| d.level).collect::<Vec<_>>(),
        vec![DependencyLevel::Epic, DependencyLevel::Task]
    );
    assert!(all.next_cursor.is_none());

    let tasks_only = f
        .store
        .list_dependencies(
            &f.project,
            &DependencyListFilters {
                level: Some(DependencyLevel::Task),
                scope_id: None,
            },
            &ListParams::default(),
        )
        .await
        .unwrap();
    assert_eq!(tasks_only.items.len(), 1);
    assert_eq!(tasks_only.items[0].dependent_id, b.as_uuid());

    let scoped = f
        .store
        .list_dependencies(
            &f.project,
            &DependencyListFilters {
                level: None,
                scope_id: Some(first.as_uuid()),
            },
            &ListParams::default(),
        )
        .await
        .unwrap();
    // The epic scope matches the task arm's parent only.
    assert_eq!(scoped.items.len(), 1);
    assert_eq!(scoped.items[0].level, DependencyLevel::Task);

    // Keyset paging across the union.
    let page1 = f
        .store
        .list_dependencies(
            &f.project,
            &DependencyListFilters::default(),
            &ListParams {
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(page1.items.len(), 1);
    let page2 = f
        .store
        .list_dependencies(
            &f.project,
            &DependencyListFilters::default(),
            &ListParams {
                limit: Some(1),
                cursor: page1.next_cursor,
                include_archived: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 1);
    assert_ne!(page1.items[0].id, page2.items[0].id);
    assert!(page2.next_cursor.is_none());
}
