//! Tool calls against a live daemon: refusals, Problems, held leases and lost replies.

mod common;

use common::{Mcp, World, key, keyed, revision, to_json, typed, uuid};
use serde_json::{Value, json};
use shepherd_client::{Error, types::ClaimInput};
use shepherd_server::testing::Reply;
use shepherd_server::testing::parity::same_problem;

/// A planning project whose plans are agent-reviewed and whose work is human-reviewed.
fn planned() -> Value {
    json!({
        "proposal_gate": false,
        "planning_required": true,
        "plan_review": "agent",
        "work_review": "human",
        "memory": true,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_and_identity_fields_are_refused_before_sending() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    let before = (
        w.history(seed.project).await,
        w.get_task(seed.project, task).await,
    );

    for smuggled in [
        "lease_token",
        "owner_token",
        "authorization",
        "actor_id",
        "actor_kind",
    ] {
        let mut arguments = mcp
            .claim_args(seed.project, task, "execute", json!({}))
            .await;
        arguments[smuggled] = json!("x");
        let detail = mcp.call("shepherd_claim_task", arguments).await.refused();
        assert!(detail.contains(&format!("`{smuggled}`")), "{detail}");
    }
    let mut arguments = mcp
        .claim_args(seed.project, task, "execute", json!({}))
        .await;
    arguments["ttl_seconds"] = json!("forever");
    let detail = mcp.call("shepherd_claim_task", arguments).await.refused();
    assert!(detail.contains("invalid type"), "{detail}");

    let after = (
        w.history(seed.project).await,
        w.get_task(seed.project, task).await,
    );
    assert_eq!(before, after, "a refused call changes nothing");
    mcp.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stale_revision_is_is_error_with_the_problem() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    let mut arguments = mcp
        .claim_args(seed.project, task, "execute", json!({}))
        .await;
    arguments["expected_revision"] = json!(revision(&w.get_task(seed.project, task).await) + 1);
    let before = w.get_task(seed.project, task).await;

    let problem = mcp
        .call("shepherd_claim_task", arguments)
        .await
        .problem("revision_conflict");
    assert_eq!(problem["status"], 412);
    assert_eq!(w.get_task(seed.project, task).await, before);
    mcp.finish().await;
}

/// The same claim attempted through MCP and straight through the REST client.
async fn both_ways(
    w: &World,
    mcp: &mut Mcp,
    agent: &common::Agent,
    arguments: Value,
) -> (Value, Value) {
    let through_mcp = mcp
        .call("shepherd_claim_task", arguments.clone())
        .await
        .err();
    let body: ClaimInput = typed(json!({
        "phase": arguments["phase"],
        "submission_id": arguments["submission_id"],
    }));
    let opts = keyed().if_match(arguments["expected_revision"].as_u64().unwrap());
    let project = arguments["project_id"].as_str().unwrap().parse().unwrap();
    let task = arguments["task_id"].as_str().unwrap().parse().unwrap();
    let rest = match w.rest(agent).claim_task(project, task, &body, &opts).await {
        Err(Error::Api(problem)) => to_json(problem),
        other => panic!("REST accepted what MCP refused: {other:?}"),
    };
    (through_mcp, rest)
}

#[tokio::test(flavor = "multi_thread")]
async fn self_review_problem_matches_rest() {
    let w = World::start().await;
    let planner = w.agent("planner").await;
    let seed = w.project(planned()).await;
    let task = w
        .task(&seed, json!({ "title": "T", "type_key": "code" }))
        .await;
    let p = seed.project;
    let mut mcp = w.mcp(&planner).await;

    let grant = mcp.claim(p, task, "plan", json!({})).await.ok();
    mcp.plan(p, task, uuid(&grant["claim"])).await;
    let submission = w.pending(p, task).await;

    let arguments = mcp
        .claim_args(
            p,
            task,
            "review",
            json!({ "submission_id": uuid(&submission) }),
        )
        .await;
    let (through_mcp, rest) = both_ways(&w, &mut mcp, &planner, arguments).await;
    assert_eq!(through_mcp["code"], "producer_cannot_review");
    same_problem(&through_mcp, &rest);
    mcp.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn human_policy_review_by_agent_matches_rest() {
    let w = World::start().await;
    let (executor, reviewer) = (w.agent("executor").await, w.agent("reviewer").await);
    let (seed, task) = w.seed().await;
    let p = seed.project;
    let mut doer = w.mcp(&executor).await;
    let grant = doer.claim(p, task, "execute", json!({})).await.ok();
    doer.handoff(p, task, uuid(&grant["claim"])).await;
    let submission = w.pending(p, task).await;
    assert_eq!(submission["policy"], "human");

    let mut mcp = w.mcp(&reviewer).await;
    let arguments = mcp
        .claim_args(
            p,
            task,
            "review",
            json!({ "submission_id": uuid(&submission) }),
        )
        .await;
    let (through_mcp, rest) = both_ways(&w, &mut mcp, &reviewer, arguments).await;
    same_problem(&through_mcp, &rest);
    doer.finish().await;
    mcp.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claim_results_never_carry_the_lease_the_server_holds() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let p = seed.project;
    let mut mcp = w.mcp(&agent).await;

    let arguments = mcp
        .claim_args(p, task, "execute", json!({ "ttl_seconds": 60 }))
        .await;
    let grant = mcp
        .call("shepherd_claim_task", arguments.clone())
        .await
        .ok();
    assert_eq!(
        grant.as_object().unwrap().len(),
        2,
        "claim and context only: {grant}"
    );
    let claim = uuid(&grant["claim"]);

    // A same-key REST replay returns the stored grant, lease included.
    let body: ClaimInput = typed(json!({ "phase": "execute", "ttl_seconds": 60 }));
    let opts = shepherd_client::CallOptions::new()
        .idempotency_key(
            arguments["idempotency_key"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
        )
        .if_match(arguments["expected_revision"].as_u64().unwrap());
    let replay = w
        .rest(&agent)
        .claim_task(p, task, &body, &opts)
        .await
        .unwrap();
    assert_eq!(replay.claim.id, claim);
    let lease = replay.lease_token.expose().to_string();

    let renewed = mcp
        .get(
            "shepherd_renew_claim",
            json!({ "project_id": p, "claim_id": claim, "idempotency_key": key(), "ttl_seconds": 600 }),
        )
        .await;
    assert!(renewed["expires_at"].as_str() > grant["claim"]["expires_at"].as_str());
    let session = mcp.handoff(p, task, claim).await;
    assert_eq!(session["claim_id"], json!(claim), "{session}");

    let transcript = mcp.transcript.join("\n");
    assert!(
        lease.len() >= 16 && !transcript.contains(&lease),
        "the lease reached stdout"
    );
    let exit = mcp.close().await;
    assert!(!exit.stderr.contains(&lease));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ended_claim_still_replays_a_same_key_retry() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let p = seed.project;
    let mut mcp = w.mcp(&agent).await;

    // Each retry stands for a reply the client lost after this server returned it.
    let claim = uuid(&mcp.claim(p, task, "execute", json!({})).await.ok()["claim"]);
    let release = json!({ "project_id": p, "claim_id": claim, "idempotency_key": key() });
    let released = mcp.get("shepherd_release_claim", release.clone()).await;
    assert_eq!(released["status"], "released");
    assert_eq!(mcp.get("shepherd_release_claim", release).await, released);

    let claim = uuid(&mcp.claim(p, task, "execute", json!({})).await.ok()["claim"]);
    let report = mcp.handoff_args(p, task, claim).await;
    let session = mcp.get("shepherd_report_claim", report.clone()).await;
    assert_eq!(mcp.get("shepherd_report_claim", report).await, session);
    assert_eq!(w.sessions(p, task).await.len(), 1);

    // A new command on an ended claim is the daemon's to refuse.
    mcp.call(
        "shepherd_renew_claim",
        json!({ "project_id": p, "claim_id": claim, "idempotency_key": key() }),
    )
    .await
    .problem("lease_invalid");
    mcp.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_claim_handle_is_in_band_with_recovery_hint() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let (other, _) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    let before = w.history(seed.project).await;
    let detail = mcp
        .call(
            "shepherd_report_claim",
            json!({ "project_id": seed.project, "claim_id": key(), "idempotency_key": key(),
                    "outcome": "failed", "summary": "x", "document_revision_ids": [], "links": [] }),
        )
        .await
        .refused();
    assert!(detail.contains("shepherd_claim_task"), "{detail}");
    assert!(detail.contains("same idempotency_key"), "{detail}");
    assert_eq!(w.history(seed.project).await, before);

    let claim = uuid(
        &mcp.claim(seed.project, task, "execute", json!({}))
            .await
            .ok()["claim"],
    );
    let before = w.history(other.project).await;
    let detail = mcp
        .call(
            "shepherd_renew_claim",
            json!({ "project_id": other.project, "claim_id": claim, "idempotency_key": key() }),
        )
        .await
        .refused();
    assert!(detail.contains("is not in project"), "{detail}");
    assert_eq!(w.history(other.project).await, before);
    mcp.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replayed_claim_reattaches_after_restart() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let p = seed.project;
    let mut first = w.mcp(&agent).await;
    let arguments = first.claim_args(p, task, "execute", json!({})).await;
    let grant = first
        .call("shepherd_claim_task", arguments.clone())
        .await
        .ok();
    let claim = uuid(&grant["claim"]);
    first.finish().await;

    let mut second = w.mcp(&agent).await;
    let renew = json!({ "project_id": p, "claim_id": claim, "idempotency_key": key() });
    let detail = second
        .call("shepherd_renew_claim", renew.clone())
        .await
        .refused();
    assert!(detail.contains("holds no lease"), "{detail}");
    let replayed = second.get("shepherd_claim_task", arguments).await;
    assert_eq!(replayed, grant, "the daemon replays the stored grant");
    second.get("shepherd_renew_claim", renew).await;
    second.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hierarchy_command_replays_a_same_key_retry_after_a_lost_reply() {
    let w = World::relayed().await;
    let agent = w.agent("planner").await;
    let (seed, _) = w.seed().await;
    let p = seed.project;
    let mut mcp = w.mcp(&agent).await;
    let create = json!({ "project_id": p, "epic_id": seed.epic, "idempotency_key": key(),
                         "title": "Split the parser", "type_key": "code" });

    w.relay().set(Reply::Cut);
    let lost = mcp.call("shepherd_create_task", create.clone()).await.err();
    assert_eq!(lost["unknown_outcome"], true, "{lost}");
    assert!(
        lost["detail"]
            .as_str()
            .unwrap()
            .contains("same idempotency_key"),
        "{lost}"
    );

    w.relay().set(Reply::Pass);
    let created = mcp.get("shepherd_create_task", create).await;
    let tasks = to_json(w.owner.list_tasks(p, &Default::default()).await.unwrap());
    let named: Vec<&Value> = tasks["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|task| task["title"] == "Split the parser")
        .collect();
    assert_eq!(
        named.len(),
        1,
        "four lost attempts and a retry made one task"
    );
    assert_eq!(named[0]["id"], created["id"]);
    mcp.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_reply_is_unknown_outcome_and_keyed_retry_does_not_duplicate() {
    let w = World::relayed().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let p = seed.project;
    let mut mcp = w.mcp(&agent).await;
    let claim = uuid(&mcp.claim(p, task, "execute", json!({})).await.ok()["claim"]);
    let report = mcp.handoff_args(p, task, claim).await;

    w.relay().set(Reply::Cut);
    let lost = mcp
        .call("shepherd_report_claim", report.clone())
        .await
        .err();
    assert_eq!(
        (&lost["code"], &lost["unknown_outcome"]),
        (&json!("client_transport"), &json!(true)),
        "{lost}"
    );
    assert!(
        lost["detail"]
            .as_str()
            .unwrap()
            .contains("same idempotency_key"),
        "{lost}"
    );
    let read = mcp
        .call(
            "shepherd_get_task",
            json!({ "project_id": p, "task_id": task }),
        )
        .await
        .err();
    assert!(
        read["detail"].as_str().unwrap().contains("safe to repeat"),
        "{read}"
    );

    w.relay().set(Reply::Pass);
    let session = mcp.get("shepherd_report_claim", report).await;
    let sessions = w.sessions(p, task).await;
    assert_eq!(
        sessions.len(),
        1,
        "four lost attempts and a retry made one session"
    );
    assert_eq!(sessions[0]["id"], session["id"]);
    mcp.finish().await;
}

/// Every tool, given schema-valid arguments, reaches the daemon: a response or a Problem,
/// never a local failure (a held lease is the one thing a fresh process cannot have).
#[tokio::test(flavor = "multi_thread")]
async fn every_tool_reaches_the_daemon() {
    let w = World::start().await;
    let agent = w.agent("prober").await;
    let (seed, task) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    let known = json!({
        "project_id": seed.project, "goal_id": seed.goal, "epic_id": seed.epic, "task_id": task,
    });
    for tool in mcp.tools().await {
        let name = tool["name"].as_str().unwrap().to_string();
        let schema = &tool["inputSchema"];
        let mut arguments = json!({});
        for (field, property) in schema["properties"].as_object().unwrap() {
            if field != "cursor" {
                arguments[field] = known
                    .get(field)
                    .cloned()
                    .unwrap_or_else(|| sample(property));
            }
        }
        let validator = jsonschema_067::options()
            .should_validate_formats(true)
            .build(schema)
            .unwrap();
        assert!(validator.is_valid(&arguments), "{name}: {arguments}");

        let outcome = mcp.call(&name, arguments).await;
        if outcome.0["isError"] == true {
            let failure = outcome.err();
            if failure["code"] == "client_usage" {
                let detail = failure["detail"].as_str().unwrap();
                assert!(detail.contains("holds no lease"), "{name}: {failure}");
            } else {
                assert!(failure["request_id"].is_string(), "{name}: {failure}");
            }
        }
    }
    mcp.finish().await;
}

/// A minimal value of a property schema.
fn sample(property: &Value) -> Value {
    if let Some(first) = property["enum"].get(0) {
        return first.clone();
    }
    match property["type"].as_str() {
        Some("integer") => property["minimum"]
            .as_u64()
            .map_or(json!(1), |min| json!(min.max(1))),
        Some("boolean") => json!(false),
        Some("array") => {
            let min = property["minItems"].as_u64().unwrap_or(0) as usize;
            Value::Array(vec![sample(&property["items"]); min])
        }
        _ => match property["format"].as_str() {
            Some("uuid") => json!(key()),
            Some("date-time") => json!("2026-01-01T00:00:00Z"),
            Some("uri") => json!("https://example.test/"),
            _ => json!("x"),
        },
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn report_learnings_reach_the_session_and_the_epic_learnings_tool() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    // Work review none: the report accepts inline, so the learning is immediate.
    let seed = w
        .project(json!({
            "proposal_gate": false,
            "planning_required": false,
            "plan_review": "human",
            "work_review": "none",
            "memory": true,
        }))
        .await;
    let task = w
        .task(&seed, json!({ "title": "T", "type_key": "code" }))
        .await;
    let p = seed.project;
    let mut mcp = w.mcp(&agent).await;

    let claim = uuid(&mcp.claim(p, task, "execute", json!({})).await.ok()["claim"]);
    let mut report = mcp.handoff_args(p, task, claim).await;
    report["learnings"] = json!("what the next task should know");
    let session = mcp.get("shepherd_report_claim", report).await;
    assert_eq!(
        session["learnings"],
        json!("what the next task should know"),
        "{session}"
    );

    let page = mcp
        .get(
            "shepherd_list_epic_learnings",
            json!({ "project_id": p, "epic_id": seed.epic }),
        )
        .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1, "{page}");
    assert_eq!(
        page["items"][0]["body"],
        json!("what the next task should know")
    );
    assert_eq!(page["items"][0]["task_id"], json!(task.to_string()));
    mcp.finish().await;
}
