//! plan/examples/planning-handoff.md through MCP: a planner, an independent reviewer and a
//! later executor, each its own `shepherd-mcp` process; the owner keeps the human gates.

mod common;

use common::{Mcp, World, keyed, to_json, typed, uuid};
use serde_json::json;
use uuid::Uuid;

/// Space Game: Targeting depends on Combat foundation; plans get agent review, work human review.
struct Game {
    project: Uuid,
    foundation: Uuid,
    targeting: Uuid,
    combat_loop: Uuid,
    implement: Uuid,
}

async fn space_game(w: &World) -> Game {
    let seed = w
        .project(json!({
            "proposal_gate": true,
            "planning_required": true,
            "plan_review": "agent",
            "work_review": "human",
            "memory": false,
        }))
        .await;
    let p = seed.project;
    let targeting = w
        .owner
        .create_epic(
            p,
            &typed(json!({ "goal_id": seed.goal, "title": "Targeting" })),
            &keyed(),
        )
        .await
        .unwrap()
        .id;
    let edge = json!({ "level": "epic", "dependent_id": targeting, "prerequisite_id": seed.epic });
    w.owner
        .create_dependency(p, &typed(edge), &keyed())
        .await
        .unwrap();
    let combat_loop = w
        .task(
            &seed,
            json!({ "title": "Combat loop", "type_key": "code", "planning_required": false }),
        )
        .await;
    let implement = w
        .owner
        .create_task(
            p,
            &typed(
                json!({ "epic_id": targeting, "title": "Implement targeting", "type_key": "code" }),
            ),
            &keyed(),
        )
        .await
        .unwrap()
        .id;
    Game {
        project: p,
        foundation: seed.epic,
        targeting,
        combat_loop,
        implement,
    }
}

async fn epic_status(mcp: &mut Mcp, project: Uuid, epic: Uuid) -> String {
    let epic = mcp
        .get(
            "shepherd_get_epic",
            json!({ "project_id": project, "epic_id": epic }),
        )
        .await;
    epic["status"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn planning_handoff_with_planner_reviewer_and_executor_processes() {
    let w = World::start().await;
    let (a, b, c) = (
        w.agent("planner").await,
        w.agent("reviewer").await,
        w.agent("executor").await,
    );
    let (mut planner, mut reviewer, mut executor) =
        (w.mcp(&a).await, w.mcp(&b).await, w.mcp(&c).await);
    let g = space_game(&w).await;
    let (p, t) = (g.project, g.implement);

    // 1. Planning is offered while the predecessor epic is open; execution is not.
    assert!(planner.offered(p, t, "plan").await);
    assert!(!planner.offered(p, t, "execute").await);

    // 2. The planner claims the plan phase; the epic stays open.
    let a_claim = uuid(&planner.claim(p, t, "plan", json!({})).await.ok()["claim"]);
    let current = planner.task(p, t).await;
    assert_eq!(
        (&current["status"], &current["phase"]),
        (&json!("active"), &json!("planning"))
    );
    assert_eq!(epic_status(&mut planner, p, g.targeting).await, "open");

    // 3. The plan is written, selected and reported; the claim held throughout.
    let v = planner.plan(p, t, a_claim).await;
    let current = planner.task(p, t).await;
    assert_eq!(current["phase"], "plan_review");
    let s = w.pending(p, t).await;
    assert_eq!(
        (&s["producer_id"], &s["policy"]),
        (&json!(a.id), &json!("agent"))
    );
    assert_eq!(w.sessions(p, t).await.len(), 1);

    // 4. The producer cannot review its own plan; reviewer B claims the review.
    let review = json!({ "submission_id": uuid(&s) });
    planner
        .claim(p, t, "review", review.clone())
        .await
        .problem("producer_cannot_review");
    let b_claim = uuid(&reviewer.claim(p, t, "review", review).await.ok()["claim"]);

    // 5. B reads the exact revision and approves; execution still waits on the predecessor.
    let context = reviewer
        .get(
            "shepherd_get_task_context",
            json!({ "project_id": p, "task_id": t }),
        )
        .await;
    assert_eq!(context["selected_plan"][0]["id"], v.as_str());
    let verdict = reviewer
        .get(
            "shepherd_review_submission",
            json!({
                "project_id": p, "submission_id": uuid(&s), "claim_id": b_claim,
                "expected_revision": s["revision"], "idempotency_key": common::key(),
                "decision": "approve", "reason": "Cases sufficient",
            }),
        )
        .await;
    assert_eq!(verdict["decision"], "approve");
    let current = reviewer.task(p, t).await;
    assert_eq!(current["phase"], "execution");
    assert_eq!(current["accepted_plan_submission_ids"], json!([uuid(&s)]));
    assert!(!executor.offered(p, t, "execute").await);

    // 6. Combat foundation finishes through human work review; the cascade opens execution.
    let loop_claim = executor
        .claim(p, g.combat_loop, "execute", json!({}))
        .await
        .ok();
    executor
        .handoff(p, g.combat_loop, uuid(&loop_claim["claim"]))
        .await;
    w.approve(p, &w.pending(p, g.combat_loop).await).await;
    assert_eq!(epic_status(&mut executor, p, g.foundation).await, "done");
    assert!(executor.offered(p, t, "execute").await);

    // 7. A newer, unselected note does not replace V in the executor's context.
    let note = w
        .owner
        .create_document(
            p,
            &typed(json!({
                "owner_kind": "task", "owner_id": t, "kind": "note", "title": "Later idea",
                "body": "Maybe prefer the weakest target", "links": [],
            })),
            &keyed(),
        )
        .await
        .unwrap();
    w.owner
        .create_document_revision(
            p,
            note.id,
            &typed(json!({ "body": "Prefer the weakest target", "links": [] })),
            &keyed().if_match(to_json(&note)["revision"].as_u64().unwrap()),
        )
        .await
        .unwrap();
    let grant = executor.claim(p, t, "execute", json!({})).await.ok();
    assert_eq!(grant["context"]["selected_plan"][0]["id"], v.as_str());
    assert_eq!(epic_status(&mut executor, p, g.targeting).await, "active");

    let c_claim = uuid(&grant["claim"]);
    let renewed = executor
        .get(
            "shepherd_renew_claim",
            json!({ "project_id": p, "claim_id": c_claim, "ttl_seconds": 600,
                    "idempotency_key": common::key() }),
        )
        .await;
    assert!(renewed["expires_at"].as_str() > grant["claim"]["expires_at"].as_str());
    executor.handoff(p, t, c_claim).await;
    w.approve(p, &w.pending(p, t).await).await;
    let done = executor.task(p, t).await;
    assert_eq!(
        (&done["status"], &done["phase"]),
        (&json!("done"), &json!("complete"))
    );
    for mcp in [planner, reviewer, executor] {
        mcp.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn claim_expires_without_renewal() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let p = seed.project;
    let mut mcp = w.mcp(&agent).await;
    let grant = mcp
        .claim(p, task, "execute", json!({ "ttl_seconds": 30 }))
        .await
        .ok();
    let claim = uuid(&grant["claim"]);
    let report = mcp.handoff_args(p, task, claim).await;

    w.server.clock.advance(chrono::TimeDelta::seconds(31));
    mcp.call(
        "shepherd_renew_claim",
        json!({ "project_id": p, "claim_id": claim, "idempotency_key": common::key() }),
    )
    .await
    .problem("lease_invalid");
    mcp.call("shepherd_report_claim", report)
        .await
        .problem("lease_invalid");
    assert!(w.sessions(p, task).await.is_empty());
    mcp.finish().await;
}
