// A04: creating a task races the report that finishes its epic's last required
// task, on two independent pools. SQLite serializes them, and either order
// leaves a consistent epic.

use std::sync::Arc;

use shepherd_core::error::DomainError;
use shepherd_core::model::{
    ActorKind, ClaimInput, ClaimPhase, Clock, DocumentCreate, DocumentKind, DocumentOwner,
    EpicCreate, GoalCreate, ProjectCreate, ProjectSettings, ReportInput, ReviewPolicy,
    SessionOutcome, TaskCreate,
};
use shepherd_core::storage::testing;
use tokio::sync::Barrier;

use crate::fixtures::{ctx, open_store, register};

const ROUNDS: usize = 16;

fn task_input(title: &str) -> TaskCreate {
    TaskCreate {
        title: title.into(),
        type_key: "code".into(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_created_while_its_epic_completes_either_keeps_it_open_or_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let clock = testing::test_clock();
    let reporter = Arc::new(open_store(&dir, clock.clone()).await);
    let creator = Arc::new(open_store(&dir, clock.clone()).await);
    let owner = register(&reporter, clock.now(), ActorKind::Human, "owner").await;
    let agent = register(&reporter, clock.now(), ActorKind::Agent, "agent").await;
    let settings = ProjectSettings {
        proposal_gate: false,
        planning_required: false,
        plan_review: ReviewPolicy::None,
        work_review: ReviewPolicy::None,
        memory: false,
    };
    let input = ProjectCreate {
        name: "Race".into(),
        settings: Some(settings),
        ..Default::default()
    };
    let project = reporter
        .create_project(ctx(&owner, clock.now(), None), input)
        .await;
    let project = project.unwrap().value.id;
    let goal = GoalCreate {
        title: "G".into(),
        description: None,
    };
    let goal = reporter
        .create_goal(ctx(&owner, clock.now(), None), project, goal)
        .await;
    let goal = goal.unwrap().value.id;

    let mut orders = [0; 2];
    for round in 0..ROUNDS {
        let epic = EpicCreate {
            title: format!("Epic {round}"),
            description: None,
        };
        let epic = reporter.create_epic(ctx(&owner, clock.now(), None), project, goal, epic);
        let epic = epic.await.unwrap().value.id;
        let task = reporter.create_task(
            ctx(&owner, clock.now(), None),
            project,
            epic,
            task_input("Last"),
        );
        let task = task.await.unwrap().value;
        let claim = ClaimInput {
            phase: ClaimPhase::Execute,
            submission_id: None,
            ttl_seconds: None,
        };
        let grant = reporter
            .claim_task(
                ctx(&agent, clock.now(), Some(task.revision.value())),
                project,
                task.id,
                claim,
                "claim",
            )
            .await
            .unwrap()
            .into_inner();
        let finding = DocumentCreate {
            owner: DocumentOwner::Task(task.id),
            kind: DocumentKind::Finding,
            title: "F".into(),
            body: "done".into(),
            links: Vec::new(),
        };
        let finding = reporter
            .create_document(ctx(&agent, clock.now(), None), project, finding, "finding")
            .await
            .unwrap()
            .into_inner();
        let report = ReportInput {
            outcome: SessionOutcome::Succeeded,
            summary: "done".into(),
            failure_reason: String::new(),
            pull_request_url: None,
            client: None,
            client_session_id: None,
            learnings: None,
            document_revision_ids: vec![finding.latest_revision_id.as_uuid()],
            links: serde_json::json!([]),
        };

        let start = Arc::new(Barrier::new(2));
        let reported = {
            let (store, start, agent) = (reporter.clone(), start.clone(), agent.clone());
            let context = ctx(&agent, clock.now(), None);
            let token = grant.lease_token.clone();
            tokio::spawn(async move {
                start.wait().await;
                store
                    .report_claim(context, project, grant.claim.id, &token, report, "report")
                    .await
            })
        };
        let created = {
            let (store, start) = (creator.clone(), start.clone());
            let context = ctx(&owner, clock.now(), None);
            tokio::spawn(async move {
                start.wait().await;
                store
                    .create_task(context, project, epic, task_input("Late"))
                    .await
            })
        };
        reported
            .await
            .unwrap()
            .expect("the report commits in either order");
        let created = created.await.unwrap();

        let (status, tasks, open): (String, i64, i64) = sqlx::query_as(
            "SELECT e.status, (SELECT COUNT(*) FROM tasks t WHERE t.epic_id = e.id), \
             (SELECT COUNT(*) FROM tasks t WHERE t.epic_id = e.id AND t.status != 'done') \
             FROM epics e WHERE e.id = ?1",
        )
        .bind(epic.to_string())
        .fetch_one(reporter.pool())
        .await
        .unwrap();
        match created {
            Ok(_) => {
                assert_eq!(
                    (status.as_str(), tasks, open),
                    ("active", 2, 1),
                    "round {round}"
                );
                orders[0] += 1;
            }
            Err(DomainError::TerminalScope) => {
                assert_eq!(
                    (status.as_str(), tasks, open),
                    ("done", 1, 0),
                    "round {round}"
                );
                orders[1] += 1;
            }
            Err(err) => panic!("round {round}: unexpected {err:?}"),
        }
    }
    eprintln!(
        "created first {} times, completed first {} times",
        orders[0], orders[1]
    );
}
