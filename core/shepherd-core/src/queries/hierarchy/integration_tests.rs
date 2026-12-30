use std::sync::Arc;

use uuid::Uuid;

use super::*;
use crate::commands::CommandContext;
use crate::model::{
    Actor, ActorKind, Clock, CommandId, GoalCreate, ProjectCreate, ProjectSettings, TestClock,
};
use crate::storage::open;
use crate::storage::rows::insert_actor;
use crate::storage::testing::{store_options, test_clock};

struct Fixture {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    owner: Actor,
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
    Fixture {
        _dir: dir,
        clock,
        store,
        owner,
    }
}

fn ctx(f: &Fixture) -> CommandContext {
    CommandContext {
        actor: f.owner.clone(),
        command_id: CommandId::generate(f.clock.now()),
        idempotency_key: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        request_hash: Some("test-request".into()),
        expected_revision: None,
    }
}

async fn project(f: &Fixture, name: &str) -> Project {
    f.store
        .create_project(
            ctx(f),
            ProjectCreate {
                name: name.to_string(),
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
            ctx(f),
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

async fn seed_epic(f: &Fixture, project: ProjectId, goal: GoalId, status: &str) {
    let now = format_ts(&f.clock.now());
    let cancelled = status == "cancelled";
    sqlx::query(
            "INSERT INTO epics (id, revision, created_at, updated_at, project_id, goal_id, \
             title, description, status, archived, cancellation_actor_id, cancellation_reason, \
             cancellation_created_at) VALUES (?1, 1, ?2, ?2, ?3, ?4, 'epic', '', ?5, 0, ?6, ?7, ?8)",
        )
        .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
        .bind(&now)
        .bind(project.to_string())
        .bind(goal.to_string())
        .bind(status)
        .bind(cancelled.then(|| f.owner.id.to_string()))
        .bind(cancelled.then_some("not needed"))
        .bind(cancelled.then_some(now.clone()))
        .execute(f.store.pool())
        .await
        .unwrap();
}

#[tokio::test]
async fn epic_counts_aggregate_statuses_and_derive_completion() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let mixed = goal(&f, project.id, "mixed").await;
    let done = goal(&f, project.id, "done").await;
    for status in ["done", "done", "cancelled", "open"] {
        seed_epic(&f, project.id, mixed.id, status).await;
    }
    for status in ["done", "done"] {
        seed_epic(&f, project.id, done.id, status).await;
    }

    let mixed_fetched = f.store.get_goal(&project.id, &mixed.id).await.unwrap();
    assert_eq!(
        mixed_fetched.epic_counts,
        Counts {
            total: 4,
            done: 2,
            cancelled: 1,
            waived: 0
        }
    );
    assert!(!mixed_fetched.completed);

    let done_fetched = f.store.get_goal(&project.id, &done.id).await.unwrap();
    assert_eq!(done_fetched.epic_counts.total, 2);
    assert!(done_fetched.completed);

    let project_fetched = f.store.get_project(&project.id).await.unwrap();
    assert_eq!(
        project_fetched.epic_counts,
        Counts {
            total: 6,
            done: 4,
            cancelled: 1,
            waived: 0
        }
    );

    // Lists attach the same batched counts.
    let listed = f
        .store
        .list_goals(&project.id, &ListParams::default())
        .await
        .unwrap();
    let listed_done = listed.items.iter().find(|g| g.id == done.id).unwrap();
    assert!(listed_done.completed);
    let projects = f.store.list_projects(&ListParams::default()).await.unwrap();
    assert_eq!(projects.items[0].epic_counts.total, 6);
}

#[tokio::test]
async fn goal_pages_tiebreak_on_id_and_terminate() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let g1 = goal(&f, project.id, "g1").await;
    let g2 = goal(&f, project.id, "g2").await;
    f.clock.advance(chrono::TimeDelta::milliseconds(3));
    let g3 = goal(&f, project.id, "g3").await;

    let params = |cursor: Option<String>| ListParams {
        limit: Some(2),
        cursor,
        include_archived: false,
    };
    let page1 = f
        .store
        .list_goals(&project.id, &params(None))
        .await
        .unwrap();
    assert_eq!(
        page1.items.iter().map(|g| g.id).collect::<Vec<_>>(),
        vec![g1.id, g2.id]
    );
    let page2 = f
        .store
        .list_goals(&project.id, &params(page1.next_cursor))
        .await
        .unwrap();
    assert_eq!(page2.items[0].id, g3.id);
    assert!(page2.next_cursor.is_none());
}

#[tokio::test]
async fn cursors_bind_to_endpoint_filters_and_scope() {
    let f = fixture().await;
    let project_a = project(&f, "A").await;
    let project_b = project(&f, "B").await;
    for title in ["g1", "g2", "g3"] {
        goal(&f, project_a.id, title).await;
        f.clock.advance(chrono::TimeDelta::milliseconds(1));
    }
    let cursor = f
        .store
        .list_goals(
            &project_a.id,
            &ListParams {
                limit: Some(2),
                cursor: None,
                include_archived: false,
            },
        )
        .await
        .unwrap()
        .next_cursor
        .unwrap();

    let reuse = |cursor: &str, include_archived: bool| ListParams {
        limit: Some(2),
        cursor: Some(cursor.to_string()),
        include_archived,
    };
    for err in [
        f.store
            .list_goals(&project_a.id, &reuse(&cursor, true))
            .await
            .unwrap_err(),
        f.store
            .list_goals(&project_b.id, &reuse(&cursor, false))
            .await
            .unwrap_err(),
        f.store
            .list_projects(&reuse(&cursor, false))
            .await
            .unwrap_err(),
        f.store
            .list_task_types(&project_a.id, &reuse(&cursor, false))
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(err, DomainError::InvalidCursor(_)));
    }

    let unknown = ProjectId::generate(f.clock.now());
    assert!(matches!(
        f.store
            .list_goals(&unknown, &ListParams::default())
            .await
            .unwrap_err(),
        DomainError::NotFound
    ));
    assert!(matches!(
        f.store
            .list_task_types(&unknown, &ListParams::default())
            .await
            .unwrap_err(),
        DomainError::NotFound
    ));
    assert!(matches!(
        f.store.get_project(&unknown).await.unwrap_err(),
        DomainError::NotFound
    ));
    let foreign_goal = goal(&f, project_a.id, "g4").await;
    assert!(matches!(
        f.store
            .get_goal(&project_b.id, &foreign_goal.id)
            .await
            .unwrap_err(),
        DomainError::NotFound
    ));
}

#[tokio::test]
async fn archived_goals_are_hidden_unless_requested() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let live = goal(&f, project.id, "live").await;
    let archived = goal(&f, project.id, "archived").await;
    sqlx::query(
        "UPDATE goals SET archived = 1, archive_actor_id = ?1, \
             archive_reason = 'shelved', archive_created_at = ?2 WHERE id = ?3",
    )
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(archived.id.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let visible = f
        .store
        .list_goals(&project.id, &ListParams::default())
        .await
        .unwrap();
    assert_eq!(
        visible.items.iter().map(|g| g.id).collect::<Vec<_>>(),
        vec![live.id]
    );

    let all = f
        .store
        .list_goals(
            &project.id,
            &ListParams {
                include_archived: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let record = all
        .items
        .iter()
        .find(|g| g.id == archived.id)
        .unwrap()
        .archive
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(record.reason, "shelved");
    assert_eq!(record.actor_id, f.owner.id);
}

#[tokio::test]
async fn task_type_lists_page_in_creation_order() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let page1 = f
        .store
        .list_task_types(
            &project.id,
            &ListParams {
                limit: Some(4),
                cursor: None,
                include_archived: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(page1.items.len(), 4);
    let page2 = f
        .store
        .list_task_types(
            &project.id,
            &ListParams {
                limit: Some(4),
                cursor: page1.next_cursor,
                include_archived: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 3);
    assert!(page2.next_cursor.is_none());
    let keys: Vec<&str> = page1
        .items
        .iter()
        .chain(page2.items.iter())
        .map(|t| t.key.as_str())
        .collect();
    assert_eq!(
        keys,
        [
            "code",
            "research",
            "design",
            "documentation",
            "test",
            "other",
            "memory"
        ]
    );
    assert!(page1.items.iter().all(|t| t.builtin));
}

async fn epic(f: &Fixture, project: ProjectId, goal: GoalId, title: &str) -> Epic {
    f.store
        .create_epic(
            ctx(f),
            project,
            goal,
            crate::model::EpicCreate {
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
            ctx(f),
            project,
            epic,
            crate::model::TaskCreate {
                title: title.to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value
}

#[tokio::test]
async fn epic_get_and_list_with_task_counts() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e1 = epic(&f, project.id, goal.id, "e1").await;
    let _t1 = task(&f, project.id, e1.id, "t1").await;
    let _t2 = task(&f, project.id, e1.id, "t2").await;

    let fetched = f.store.get_epic(&project.id, &e1.id).await.unwrap();
    assert_eq!(fetched.task_counts.total, 2);
    assert_eq!(fetched.task_counts.done, 0);

    let page = f
        .store
        .list_epics(
            &project.id,
            &EpicListFilters {
                goal_id: Some(goal.id),
                ..Default::default()
            },
            &ListParams::default(),
        )
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].task_counts.total, 2);
}

#[tokio::test]
async fn task_get_and_list() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let t = task(&f, project.id, e.id, "T").await;

    let fetched = f.store.get_task(&project.id, &t.id).await.unwrap();
    assert_eq!(fetched.title, "T");
    assert_eq!(fetched.epic_id, e.id);

    let page = f
        .store
        .list_tasks(
            &project.id,
            &TaskListFilters {
                epic_id: Some(e.id),
                ..Default::default()
            },
            &ListParams::default(),
        )
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, t.id);
}

#[tokio::test]
async fn epic_and_task_reads_scope_by_project() {
    let f = fixture().await;
    let project_a = project(&f, "A").await;
    let project_b = project(&f, "B").await;
    let goal_a = goal(&f, project_a.id, "GA").await;
    let e = epic(&f, project_a.id, goal_a.id, "E").await;
    let t = task(&f, project_a.id, e.id, "T").await;

    assert!(matches!(
        f.store.get_epic(&project_b.id, &e.id).await.unwrap_err(),
        DomainError::NotFound
    ));
    assert!(matches!(
        f.store.get_task(&project_b.id, &t.id).await.unwrap_err(),
        DomainError::NotFound
    ));
    assert!(matches!(
        f.store
            .list_epics(
                &project_a.id,
                &EpicListFilters {
                    goal_id: Some(GoalId::generate(f.clock.now())),
                    ..Default::default()
                },
                &ListParams::default()
            )
            .await
            .unwrap_err(),
        DomainError::NotFound
    ));
    assert!(matches!(
        f.store
            .list_tasks(
                &project_a.id,
                &TaskListFilters {
                    epic_id: Some(EpicId::generate(f.clock.now())),
                    ..Default::default()
                },
                &ListParams::default()
            )
            .await
            .unwrap_err(),
        DomainError::NotFound
    ));
}

#[tokio::test]
async fn task_counts_include_waived_tasks() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let now = format_ts(&f.clock.now());
    let owner_id = f.owner.id.to_string();

    // Seed: 1 done, 1 cancelled, 1 cancelled+waived.
    for (status, cancelled, waiver) in [
        ("done", false, false),
        ("cancelled", true, false),
        ("cancelled", true, true),
    ] {
        let id = crate::model::TaskId::generate(f.clock.now()).to_string();
        sqlx::query(
            "INSERT INTO tasks (id, revision, created_at, updated_at, project_id, \
                 epic_id, title, description, type_key, status, phase, planning_required, \
                 plan_review, work_review, archived, attempt_count, \
                 cancellation_actor_id, cancellation_reason, cancellation_created_at, \
                 waiver_actor_id, waiver_reason, waiver_created_at) \
                 VALUES (?1, 1, ?2, ?2, ?3, ?4, 'x', '', 'code', ?5, 'complete', 0, \
                 'none', 'none', 0, 0, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(&id)
        .bind(&now)
        .bind(project.id.to_string())
        .bind(e.id.to_string())
        .bind(status)
        .bind(cancelled.then_some(&owner_id))
        .bind(cancelled.then_some("reason"))
        .bind(cancelled.then_some(now.clone()))
        .bind(waiver.then_some(&owner_id))
        .bind(waiver.then_some("waived"))
        .bind(waiver.then_some(now.clone()))
        .execute(f.store.pool())
        .await
        .unwrap();
    }

    let fetched = f.store.get_epic(&project.id, &e.id).await.unwrap();
    assert_eq!(fetched.task_counts.total, 3);
    assert_eq!(fetched.task_counts.done, 1);
    assert_eq!(fetched.task_counts.cancelled, 2);
    assert_eq!(fetched.task_counts.waived, 1);
}

#[tokio::test]
async fn epic_pages_tiebreak_on_id_and_terminate() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e1 = epic(&f, project.id, goal.id, "e1").await;
    let e2 = epic(&f, project.id, goal.id, "e2").await;
    f.clock.advance(chrono::TimeDelta::milliseconds(3));
    let e3 = epic(&f, project.id, goal.id, "e3").await;

    let page1 = f
        .store
        .list_epics(
            &project.id,
            &EpicListFilters {
                goal_id: Some(goal.id),
                ..Default::default()
            },
            &ListParams {
                limit: Some(2),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        page1.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![e1.id, e2.id]
    );
    assert!(page1.next_cursor.is_some());

    let page2 = f
        .store
        .list_epics(
            &project.id,
            &EpicListFilters {
                goal_id: Some(goal.id),
                ..Default::default()
            },
            &ListParams {
                limit: Some(2),
                cursor: page1.next_cursor,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].id, e3.id);
    assert!(page2.next_cursor.is_none());
}

#[tokio::test]
async fn task_pages_tiebreak_on_id_and_terminate() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let t1 = task(&f, project.id, e.id, "t1").await;
    let t2 = task(&f, project.id, e.id, "t2").await;
    f.clock.advance(chrono::TimeDelta::milliseconds(3));
    let t3 = task(&f, project.id, e.id, "t3").await;

    let page1 = f
        .store
        .list_tasks(
            &project.id,
            &TaskListFilters {
                epic_id: Some(e.id),
                ..Default::default()
            },
            &ListParams {
                limit: Some(2),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        page1.items.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![t1.id, t2.id]
    );

    let page2 = f
        .store
        .list_tasks(
            &project.id,
            &TaskListFilters {
                epic_id: Some(e.id),
                ..Default::default()
            },
            &ListParams {
                limit: Some(2),
                cursor: page1.next_cursor,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].id, t3.id);
    assert!(page2.next_cursor.is_none());
}

#[tokio::test]
async fn list_projects_pages_with_cursors() {
    let f = fixture().await;
    let _p1 = project(&f, "P1").await;
    let _p2 = project(&f, "P2").await;
    f.clock.advance(chrono::TimeDelta::milliseconds(3));
    let p3 = project(&f, "P3").await;

    let page1 = f
        .store
        .list_projects(&ListParams {
            limit: Some(2),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page1.items.len(), 2);
    assert!(page1.next_cursor.is_some());

    let page2 = f
        .store
        .list_projects(&ListParams {
            limit: Some(2),
            cursor: page1.next_cursor,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].id, p3.id);
    assert!(page2.next_cursor.is_none());
}
