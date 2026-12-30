//! plan/examples/planning-handoff.md through the aliases: early plan, independent review, later executor.

mod common;

use std::path::{Path, PathBuf};

use common::{Run, World, id, key, rev};
use serde_json::{Value, json};

struct Agent {
    token: PathBuf,
    id: String,
}

async fn agent(w: &World, label: &str) -> Agent {
    let token = w.path(&format!("{label}.token"));
    let issued = w
        .cmd(&format!(
            "api createAgent --body-file {} --output {}",
            w.body(&json!({ "label": label })),
            token.display()
        ))
        .await
        .json();
    Agent {
        token,
        id: id(&issued["actor"]),
    }
}

/// Space Game: Targeting depends on Combat foundation; plans get agent review, work human review.
struct Game {
    project: String,
    foundation: String,
    targeting: String,
    combat_loop: String,
    implement: String,
}

async fn create(w: &World, op: &str, project: &str, body: Value) -> Value {
    w.cmd(&format!(
        "api {op} --project-id {project} --body-file {} --idempotency-key {}",
        w.body(&body),
        key()
    ))
    .await
    .json()
}

async fn space_game(w: &World) -> Game {
    let settings = json!({
        "proposal_gate": true,
        "planning_required": true,
        "plan_review": "agent",
        "work_review": "human",
        "memory": false,
    });
    let project = w
        .cmd(&format!(
            "api createProject --body-file {} --idempotency-key {}",
            w.body(&json!({ "name": "Space Game", "settings": settings })),
            key()
        ))
        .await
        .json();
    let p = id(&project);
    let goal = create(
        w,
        "createGoal",
        &p,
        json!({ "title": "Playable combat prototype" }),
    )
    .await;
    let epic = |title: &str| json!({ "goal_id": id(&goal), "title": title });
    let foundation = create(w, "createEpic", &p, epic("Combat foundation")).await;
    let targeting = create(w, "createEpic", &p, epic("Targeting")).await;
    let edge = json!({
        "level": "epic",
        "dependent_id": id(&targeting),
        "prerequisite_id": id(&foundation),
    });
    create(w, "createDependency", &p, edge).await;
    let combat_loop = json!({
        "epic_id": id(&foundation),
        "title": "Combat loop",
        "type_key": "code",
        "planning_required": false,
    });
    let combat_loop = create(w, "createTask", &p, combat_loop).await;
    let implement =
        json!({ "epic_id": id(&targeting), "title": "Implement targeting", "type_key": "code" });
    let implement = create(w, "createTask", &p, implement).await;
    Game {
        project: p,
        foundation: id(&foundation),
        targeting: id(&targeting),
        combat_loop: id(&combat_loop),
        implement: id(&implement),
    }
}

fn listed(page: &Value, task: &str) -> bool {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == task)
}

async fn work(w: &World, who: &Agent, p: &str, phase: &str) -> Value {
    w.cmd_as(
        &who.token,
        &format!("work list --project-id {p} --phase {phase}"),
    )
    .await
    .json()
}

async fn task(w: &World, p: &str, task: &str) -> Value {
    w.cmd(&format!("task get --project-id {p} --task-id {task}"))
        .await
        .json()
}

/// `task claim` against the task's current revision; `extra` appends flags.
async fn claim(
    w: &World,
    who: &Agent,
    p: &str,
    t: &str,
    phase: &str,
    extra: &str,
) -> (Run, PathBuf) {
    let current = task(w, p, t).await;
    let lease = w.path("claim.lease");
    let run = w
        .cmd_as(
            &who.token,
            &format!(
                "task claim --project-id {p} --task-id {t} --phase {phase} --if-match {} --idempotency-key {} --save-lease {}{extra}",
                rev(&current),
                key(),
                lease.display()
            ),
        )
        .await;
    (run, lease)
}

/// The `claim report` line for a successful execution, with a handoff the executor wrote.
async fn handoff_report(w: &World, who: &Agent, p: &str, t: &str, lease: &Path) -> String {
    let handoff = json!({
        "owner_kind": "task",
        "owner_id": t,
        "kind": "handoff",
        "title": "Handoff",
        "body": "Implemented and tested",
        "links": [],
    });
    let handoff = w
        .cmd_as(
            &who.token,
            &format!(
                "api createDocument --project-id {p} --body-file {} --idempotency-key {}",
                w.body(&handoff),
                key()
            ),
        )
        .await
        .json();
    let body = json!({
        "outcome": "succeeded",
        "summary": "done",
        "document_revision_ids": [handoff["latest_revision_id"]],
        "links": [],
    });
    format!(
        "claim report --lease-file {} --body-file {} --idempotency-key {}",
        lease.display(),
        w.body(&body),
        key()
    )
}

async fn pending_submission(w: &World, p: &str, t: &str) -> Value {
    let page = w
        .cmd(&format!(
            "api listSubmissions --project-id {p} --task-id {t} --status pending"
        ))
        .await
        .json();
    assert_eq!(page["items"].as_array().unwrap().len(), 1, "{page}");
    page["items"][0].clone()
}

/// The owner approves pending human-reviewed work.
async fn approve(w: &World, p: &str, submission: &Value) {
    let review = w
        .cmd(&format!(
            "submission review --project-id {p} --submission-id {} --body-file {} --if-match {} --idempotency-key {}",
            id(submission),
            w.body(&json!({ "decision": "approve", "reason": "Verified" })),
            rev(submission),
            key()
        ))
        .await
        .json();
    assert_eq!(review["decision"], "approve");
}

#[tokio::test(flavor = "multi_thread")]
async fn planning_handoff_round_trip() {
    let w = World::start().await;
    let (a, b, c) = (
        agent(&w, "planner").await,
        agent(&w, "reviewer").await,
        agent(&w, "executor").await,
    );
    let g = space_game(&w).await;
    let (p, t) = (g.project.as_str(), g.implement.as_str());

    // 1. Planning is offered while the predecessor epic is open; execution is not.
    assert!(listed(&work(&w, &a, p, "plan").await, t));
    assert!(!listed(&work(&w, &a, p, "execute").await, t));

    // 2. The planner claims the plan phase; the epic stays open.
    let (run, a_lease) = claim(&w, &a, p, t, "plan", "").await;
    let a_claim = run.json()["claim"].clone();
    let current = task(&w, p, t).await;
    assert_eq!(
        (&current["status"], &current["phase"]),
        (&json!("active"), &json!("planning"))
    );
    let targeting = w
        .cmd(&format!(
            "api getEpic --project-id {p} --epic-id {}",
            g.targeting
        ))
        .await
        .json();
    assert_eq!(targeting["status"], "open");

    // 3. The plan is written and selected without losing the claim.
    let plan = json!({
        "owner_kind": "task",
        "owner_id": t,
        "kind": "plan",
        "title": "Targeting plan",
        "body": "Choose nearest valid target; deterministic tie-breaking; test no candidates",
        "links": [],
    });
    let document = w
        .cmd_as(
            &a.token,
            &format!(
                "api createDocument --project-id {p} --body-file {} --idempotency-key {}",
                w.body(&plan),
                key()
            ),
        )
        .await
        .json();
    let v = document["latest_revision_id"].as_str().unwrap().to_string();
    w.cmd_as(
        &a.token,
        &format!(
            "api selectTaskPlan --project-id {p} --task-id {t} --body-file {} --if-match {} --idempotency-key {}",
            w.body(&json!({ "document_revision_id": v })),
            rev(&task(&w, p, t).await),
            key()
        ),
    )
    .await
    .json();
    let active = w
        .cmd(&format!(
            "api listClaims --project-id {p} --task-id {t} --active true"
        ))
        .await
        .json();
    assert_eq!(active["items"][0]["id"], a_claim["id"]);

    // 4. Reporting creates one plan submission; a same-key retry replays the same session.
    let body = w.body(&json!({
        "outcome": "succeeded",
        "summary": "Plan drafted",
        "document_revision_ids": [v],
        "links": [],
    }));
    let line = format!(
        "claim report --lease-file {} --body-file {body} --idempotency-key {}",
        a_lease.display(),
        key()
    );
    let session = w.cmd_as(&a.token, &line).await.json();
    assert_eq!(w.cmd_as(&a.token, &line).await.json(), session);
    let sessions = w
        .cmd(&format!(
            "api listTaskSessions --project-id {p} --task-id {t}"
        ))
        .await
        .json();
    assert_eq!(sessions["items"].as_array().unwrap().len(), 1);
    let current = task(&w, p, t).await;
    assert_eq!(current["phase"], "plan_review");
    let s = pending_submission(&w, p, t).await;
    assert_eq!(
        (&s["producer_id"], &s["policy"]),
        (&json!(a.id), &json!("agent"))
    );

    // 5. The producer cannot review its own plan; reviewer B claims the review.
    let review_flag = format!(" --submission-id {}", id(&s));
    let (run, _) = claim(&w, &a, p, t, "review", &review_flag).await;
    assert_eq!(run.problem(3)["code"], "producer_cannot_review");
    let (run, b_lease) = claim(&w, &b, p, t, "review", &review_flag).await;
    let b_claim = run.json()["claim"].clone();

    // 6. B reads the exact revision and approves; execution still waits on the predecessor.
    let context = w
        .cmd_as(
            &b.token,
            &format!("task context --project-id {p} --task-id {t}"),
        )
        .await
        .json();
    assert_eq!(context["selected_plan"][0]["id"], v.as_str());
    let verdict =
        json!({ "decision": "approve", "reason": "Cases sufficient", "claim_id": id(&b_claim) });
    let review = w
        .cmd_as(
            &b.token,
            &format!(
                "submission review --project-id {p} --submission-id {} --body-file {} --if-match {} --idempotency-key {} --lease-file {}",
                id(&s),
                w.body(&verdict),
                rev(&s),
                key(),
                b_lease.display()
            ),
        )
        .await
        .json();
    assert_eq!(review["decision"], "approve");
    let current = task(&w, p, t).await;
    assert_eq!(current["phase"], "execution");
    assert_eq!(current["accepted_plan_submission_ids"], json!([id(&s)]));
    assert!(!listed(&work(&w, &c, p, "execute").await, t));

    // 7. Combat foundation finishes through human work review; the cascade opens execution.
    let (run, loop_lease) = claim(&w, &c, p, &g.combat_loop, "execute", "").await;
    run.json();
    let line = handoff_report(&w, &c, p, &g.combat_loop, &loop_lease).await;
    w.cmd_as(&c.token, &line).await.json();
    approve(&w, p, &pending_submission(&w, p, &g.combat_loop).await).await;
    let foundation = w
        .cmd(&format!(
            "api getEpic --project-id {p} --epic-id {}",
            g.foundation
        ))
        .await
        .json();
    assert_eq!(foundation["status"], "done");
    assert!(listed(&work(&w, &c, p, "execute").await, t));

    // 8. A newer, unselected note does not replace V in the executor's context.
    let note = json!({
        "owner_kind": "task",
        "owner_id": t,
        "kind": "note",
        "title": "Later idea",
        "body": "Maybe prefer the weakest target",
        "links": [],
    });
    let note = create(&w, "createDocument", p, note).await;
    w.cmd(&format!(
        "document append --project-id {p} --document-id {} --body-file {} --if-match {} --idempotency-key {}",
        id(&note),
        w.body(&json!({ "body": "Prefer the weakest target", "links": [] })),
        rev(&note),
        key()
    ))
    .await
    .json();
    let (run, c_lease) = claim(&w, &c, p, t, "execute", "").await;
    let grant = run.json();
    assert_eq!(grant["context"]["selected_plan"][0]["id"], v.as_str());
    let targeting = w
        .cmd(&format!(
            "api getEpic --project-id {p} --epic-id {}",
            g.targeting
        ))
        .await
        .json();
    assert_eq!(targeting["status"], "active");

    let renewed = w
        .cmd_as(
            &c.token,
            &format!(
                "claim renew --lease-file {} --ttl 600 --idempotency-key {}",
                c_lease.display(),
                key()
            ),
        )
        .await
        .json();
    assert!(renewed["expires_at"].as_str() > grant["claim"]["expires_at"].as_str());
    let line = handoff_report(&w, &c, p, t, &c_lease).await;
    w.cmd_as(&c.token, &line).await.json();
    approve(&w, p, &pending_submission(&w, p, t).await).await;
    let done = task(&w, p, t).await;
    assert_eq!(
        (&done["status"], &done["phase"]),
        (&json!("done"), &json!("complete"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn released_and_expired_claims_end_the_lease() {
    let w = World::start().await;
    let seed = w.seed().await;
    let executor = agent(&w, "executor").await;
    let (p, t) = (seed.project.as_str(), id(&seed.task));

    let (run, lease) = claim(&w, &executor, p, &t, "execute", "").await;
    run.json();
    let released = w
        .cmd_as(
            &executor.token,
            &format!(
                "claim release --lease-file {} --idempotency-key {}",
                lease.display(),
                key()
            ),
        )
        .await
        .json();
    assert_eq!(released["status"], "released");

    let (run, lease) = claim(&w, &executor, p, &t, "execute", " --ttl 30").await;
    run.json();
    w.server.clock.advance(chrono::TimeDelta::seconds(31));
    let renew = format!(
        "claim renew --lease-file {} --idempotency-key {}",
        lease.display(),
        key()
    );
    let problem = w.cmd_as(&executor.token, &renew).await.problem(5);
    assert_eq!(problem["code"], "lease_invalid");
    let report = handoff_report(&w, &executor, p, &t, &lease).await;
    let problem = w.cmd_as(&executor.token, &report).await.problem(5);
    assert_eq!(problem["code"], "lease_invalid");
    let sessions = w
        .cmd(&format!(
            "api listTaskSessions --project-id {p} --task-id {t}"
        ))
        .await
        .json();
    assert!(
        sessions["items"].as_array().unwrap().is_empty(),
        "{sessions}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn claim_report_with_learnings_stores_them() {
    let w = World::start().await;
    let seed = w.seed().await;
    let executor = agent(&w, "executor").await;
    let (p, t) = (seed.project.as_str(), id(&seed.task));

    let (run, lease) = claim(&w, &executor, p, &t, "execute", "").await;
    run.json();
    let handoff = json!({
        "owner_kind": "task",
        "owner_id": t,
        "kind": "handoff",
        "title": "Handoff",
        "body": "Implemented and tested",
        "links": [],
    });
    let handoff = w
        .cmd_as(
            &executor.token,
            &format!(
                "api createDocument --project-id {p} --body-file {} --idempotency-key {}",
                w.body(&handoff),
                key()
            ),
        )
        .await
        .json();
    let body = json!({
        "outcome": "succeeded",
        "summary": "done",
        "learnings": "what the next task should know",
        "document_revision_ids": [handoff["latest_revision_id"]],
        "links": [],
    });
    let session = w
        .cmd_as(
            &executor.token,
            &format!(
                "claim report --lease-file {} --body-file {} --idempotency-key {}",
                lease.display(),
                w.body(&body),
                key()
            ),
        )
        .await
        .json();
    assert_eq!(
        session["learnings"],
        json!("what the next task should know")
    );
    let sessions = w
        .cmd(&format!(
            "api listTaskSessions --project-id {p} --task-id {t}"
        ))
        .await
        .json();
    assert_eq!(
        sessions["items"][0]["learnings"],
        json!("what the next task should know")
    );
}
