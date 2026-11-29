use std::collections::HashMap;
use std::hash::Hash;

use chrono::{DateTime, Utc};
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::hierarchy::{EpicListFilters, TaskListFilters, list_epics, list_tasks};
use super::{ListParams, Page};
use crate::error::DomainError;
use crate::model::{Actor, Epic, EpicId, ProjectId, Task, TaskId};
use crate::storage::{StorageError, Store};
use crate::workflow::eligibility::{
    Eligibility, TaskSnapshot, evaluate_epic, evaluate_task, load_epic_snapshots,
    load_task_snapshots,
};

/// Wire view of a task: the resource plus the caller-dependent read-model
/// fields the REST contract requires on every Task body (plan/07).
#[derive(Debug, Clone)]
pub struct TaskView {
    pub task: Task,
    pub eligibility: Eligibility,
    pub selected_plan_revision_ids: Vec<Uuid>,
    pub accepted_plan_submission_ids: Vec<Uuid>,
}

#[derive(Debug, Clone)]
pub struct EpicView {
    pub epic: Epic,
    pub eligibility: Eligibility,
}

impl TaskView {
    pub(crate) fn new(snapshot: TaskSnapshot, eligibility: Eligibility) -> Self {
        Self {
            task: snapshot.task,
            eligibility,
            selected_plan_revision_ids: snapshot.selected_plan_revision_id.into_iter().collect(),
            accepted_plan_submission_ids: snapshot
                .accepted_plan_submission_id
                .into_iter()
                .collect(),
        }
    }
}

/// Views in request order within the caller's snapshot (plan/05: no per-node
/// queries); any id missing from the project is NotFound.
pub(crate) async fn task_views_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    ids: &[TaskId],
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<Vec<TaskView>, DomainError> {
    let snapshots = load_task_snapshots(conn, project, ids).await?;
    in_request_order(ids, snapshots, |snapshot| {
        let eligibility = evaluate_task(&snapshot, actor, now);
        TaskView::new(snapshot, eligibility)
    })
}

pub(crate) async fn epic_views_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    ids: &[EpicId],
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<Vec<EpicView>, DomainError> {
    let snapshots = load_epic_snapshots(conn, project, ids, now).await?;
    in_request_order(ids, snapshots, |snapshot| EpicView {
        eligibility: evaluate_epic(&snapshot, actor, now),
        epic: snapshot.epic,
    })
}

pub(crate) async fn task_view_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    id: TaskId,
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<TaskView, DomainError> {
    let mut views = task_views_in(conn, project, &[id], actor, now).await?;
    views.pop().ok_or(DomainError::NotFound)
}

pub(crate) async fn epic_view_in(
    conn: &mut SqliteConnection,
    project: &ProjectId,
    id: EpicId,
    actor: &Actor,
    now: DateTime<Utc>,
) -> Result<EpicView, DomainError> {
    let mut views = epic_views_in(conn, project, &[id], actor, now).await?;
    views.pop().ok_or(DomainError::NotFound)
}

// A repeated id reuses the view built for its first occurrence.
fn in_request_order<K, S, V>(
    ids: &[K],
    mut snapshots: HashMap<K, S>,
    view: impl Fn(S) -> V,
) -> Result<Vec<V>, DomainError>
where
    K: Eq + Hash,
    V: Clone,
{
    let mut views: Vec<V> = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let next = match snapshots.remove(id) {
            Some(snapshot) => view(snapshot),
            None => match ids[..index].iter().position(|earlier| earlier == id) {
                Some(first) => views[first].clone(),
                None => return Err(DomainError::NotFound),
            },
        };
        views.push(next);
    }
    Ok(views)
}

impl Store {
    pub async fn task_view(
        &self,
        project: &ProjectId,
        task: &TaskId,
        actor: &Actor,
    ) -> Result<TaskView, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let view = task_view_in(&mut tx, project, *task, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(view)
    }

    pub async fn task_views(
        &self,
        project: &ProjectId,
        ids: &[TaskId],
        actor: &Actor,
    ) -> Result<Vec<TaskView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let views = task_views_in(&mut tx, project, ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(views)
    }

    pub async fn epic_view(
        &self,
        project: &ProjectId,
        epic: &EpicId,
        actor: &Actor,
    ) -> Result<EpicView, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let view = epic_view_in(&mut tx, project, *epic, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(view)
    }

    pub async fn epic_views(
        &self,
        project: &ProjectId,
        ids: &[EpicId],
        actor: &Actor,
    ) -> Result<Vec<EpicView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let views = epic_views_in(&mut tx, project, ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(views)
    }

    /// listTasks page with each task's caller view, from one snapshot.
    pub async fn list_task_views(
        &self,
        project: &ProjectId,
        filters: &TaskListFilters,
        params: &ListParams,
        actor: &Actor,
    ) -> Result<Page<TaskView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let page = list_tasks(&mut tx, project, filters, params).await?;
        let ids: Vec<TaskId> = page.items.iter().map(|task| task.id).collect();
        let items = task_views_in(&mut tx, project, &ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(Page {
            items,
            next_cursor: page.next_cursor,
        })
    }

    /// listEpics page with each epic's caller view, from one snapshot.
    pub async fn list_epic_views(
        &self,
        project: &ProjectId,
        filters: &EpicListFilters,
        params: &ListParams,
        actor: &Actor,
    ) -> Result<Page<EpicView>, DomainError> {
        let now = self.clock().now();
        let mut tx = self.read_transaction().await?;
        let page = list_epics(&mut tx, project, filters, params).await?;
        let ids: Vec<EpicId> = page.items.iter().map(|epic| epic.id).collect();
        let items = epic_views_in(&mut tx, project, &ids, actor, now).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok(Page {
            items,
            next_cursor: page.next_cursor,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use uuid::Uuid;

    use super::*;
    use crate::commands::CommandContext;
    use crate::error::DomainError;
    use crate::model::{
        Actor, ActorId, ActorKind, Clock, CommandId, DocumentKind, EpicCreate, GoalCreate, GoalId,
        ProjectCreate, TaskCreate, TestClock,
    };
    use crate::storage::open;
    use crate::storage::rows::insert_actor;
    use crate::storage::testing::{
        create_task_document, seed_submission, store_options, test_clock,
    };

    struct Fixture {
        _dir: tempfile::TempDir,
        clock: Arc<TestClock>,
        store: Store,
        owner: Actor,
        project: ProjectId,
        goal: GoalId,
        epic: EpicId,
        task_a: TaskId,
        task_b: TaskId,
    }

    fn ctx(actor: &Actor, clock: &TestClock, expected_revision: Option<i64>) -> CommandContext {
        CommandContext {
            actor: actor.clone(),
            command_id: CommandId::generate(clock.now()),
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
            id: ActorId::generate(clock.now()),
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
        for title in ["A", "B"] {
            tasks.push(
                store
                    .create_task(
                        ctx(&owner, &clock, None),
                        project,
                        epic,
                        TaskCreate {
                            title: title.into(),
                            type_key: "code".into(),
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap()
                    .value
                    .id,
            );
        }
        Fixture {
            _dir: dir,
            clock,
            store,
            owner,
            project,
            goal,
            epic,
            task_a: tasks[0],
            task_b: tasks[1],
        }
    }

    #[tokio::test]
    async fn task_view_carries_eligibility_and_selected_plan_ids() {
        let f = fixture().await;

        let view = f
            .store
            .task_view(&f.project, &f.task_a, &f.owner)
            .await
            .unwrap();
        assert_eq!(view.task.id, f.task_a);
        assert!(view.selected_plan_revision_ids.is_empty());
        assert!(view.accepted_plan_submission_ids.is_empty());
        assert!(
            view.eligibility.can_plan || view.eligibility.can_execute,
            "a fresh owner task is actionable: {:?}",
            view.eligibility
        );

        // Views surface the stored plan pointers as 0/1-element arrays.
        let document =
            create_task_document(&f.store, &f.owner, f.project, f.task_a, DocumentKind::Plan).await;
        let selected = document.latest_revision_id.as_uuid();
        let accepted: Uuid = seed_submission(
            f.store.pool(),
            f.task_a,
            f.owner.id,
            "accepted",
            "2026-09-14T00:00:00.000Z",
        )
        .await
        .parse()
        .unwrap();
        sqlx::query(
            "UPDATE tasks SET selected_plan_revision_id = ?1, accepted_plan_submission_id = ?2 \
             WHERE id = ?3",
        )
        .bind(selected.to_string())
        .bind(accepted.to_string())
        .bind(f.task_a.to_string())
        .execute(f.store.pool())
        .await
        .unwrap();
        let view = f
            .store
            .task_view(&f.project, &f.task_a, &f.owner)
            .await
            .unwrap();
        assert_eq!(view.selected_plan_revision_ids, vec![selected]);
        assert_eq!(view.accepted_plan_submission_ids, vec![accepted]);

        // Blocking flips eligibility off with a reason.
        f.store
            .block_task(
                ctx(&f.owner, &f.clock, Some(1)),
                f.project,
                f.task_a,
                "blocked for the view test".into(),
            )
            .await
            .unwrap();
        let view = f
            .store
            .task_view(&f.project, &f.task_a, &f.owner)
            .await
            .unwrap();
        assert!(!view.eligibility.can_plan && !view.eligibility.can_execute);
        assert!(!view.eligibility.reasons.is_empty());

        // Batches preserve input order; unknown ids are NotFound.
        let views = f
            .store
            .task_views(&f.project, &[f.task_b, f.task_a], &f.owner)
            .await
            .unwrap();
        assert_eq!(views[0].task.id, f.task_b);
        assert_eq!(views[1].task.id, f.task_a);
        assert!(matches!(
            f.store
                .task_views(
                    &f.project,
                    &[f.task_a, TaskId::generate(f.clock.now())],
                    &f.owner
                )
                .await,
            Err(DomainError::NotFound)
        ));
    }

    #[tokio::test]
    async fn epic_view_matches_graph_node_eligibility() {
        let f = fixture().await;
        let view = f
            .store
            .epic_view(&f.project, &f.epic, &f.owner)
            .await
            .unwrap();
        assert_eq!(view.epic.id, f.epic);

        let graph = f
            .store
            .get_goal_graph(&f.owner, &f.project, &f.goal)
            .await
            .unwrap();
        let node = graph
            .nodes
            .iter()
            .find(|node| node.id == f.epic.as_uuid())
            .unwrap();
        assert_eq!(view.eligibility, node.eligibility);

        assert!(matches!(
            f.store
                .epic_view(&f.project, &EpicId::generate(f.clock.now()), &f.owner)
                .await,
            Err(DomainError::NotFound)
        ));
    }

    #[tokio::test]
    async fn batches_repeat_the_view_of_a_repeated_id() {
        let f = fixture().await;
        let views = f
            .store
            .task_views(&f.project, &[f.task_a, f.task_b, f.task_a], &f.owner)
            .await
            .unwrap();
        let ids: Vec<TaskId> = views.iter().map(|view| view.task.id).collect();
        assert_eq!(ids, [f.task_a, f.task_b, f.task_a]);

        let epics = f
            .store
            .epic_views(&f.project, &[f.epic, f.epic], &f.owner)
            .await
            .unwrap();
        assert_eq!(epics.len(), 2);
        assert!(epics.iter().all(|view| view.epic.id == f.epic));
    }

    #[tokio::test]
    async fn list_views_match_single_reads() {
        let f = fixture().await;
        let params = crate::queries::ListParams::default();
        let tasks = f
            .store
            .list_task_views(&f.project, &Default::default(), &params, &f.owner)
            .await
            .unwrap();
        let ids: Vec<TaskId> = tasks.items.iter().map(|view| view.task.id).collect();
        assert_eq!(ids, [f.task_a, f.task_b]);
        let single = f
            .store
            .task_view(&f.project, &f.task_b, &f.owner)
            .await
            .unwrap();
        assert_eq!(tasks.items[1].eligibility, single.eligibility);

        let epics = f
            .store
            .list_epic_views(&f.project, &Default::default(), &params, &f.owner)
            .await
            .unwrap();
        assert_eq!(epics.items.len(), 1);
        assert_eq!(epics.items[0].epic.id, f.epic);
    }
}
