// What agents do over the live daemon: register, build a board, execute and review.

use serde_json::{Value, json};

use crate::live::{Client, Live, Reply, if_match, lease};

pub struct Agent {
    pub id: String,
    pub token: String,
}

pub fn agents(live: &Live, count: usize) -> Vec<Agent> {
    (0..count)
        .map(|i| {
            let reply = live.client.send(
                &live.owner,
                "POST",
                "/api/v1/agents",
                &[],
                Some(&json!({ "label": format!("agent-{i}") })),
            );
            assert_eq!(reply.status, 201, "{}", reply.body);
            Agent {
                id: reply.body["actor"]["id"].as_str().unwrap().to_string(),
                token: reply.body["token"].as_str().unwrap().to_string(),
            }
        })
        .collect()
}

/// A project whose work is reviewed by agents, with `count` open tasks in one epic.
pub struct Board {
    pub base: String,
    pub epic: String,
    pub tasks: Vec<String>,
}

pub fn agent_reviewed_board(live: &Live, count: usize) -> Board {
    let c = &live.client;
    let project = c.created(
        &live.owner,
        "/api/v1/projects",
        &json!({
            "name": "Ten agents",
            "settings": {
                "proposal_gate": true,
                "planning_required": false,
                "plan_review": "agent",
                "work_review": "agent",
                "memory": false,
            },
        }),
    );
    let base = format!("/api/v1/projects/{}", project["id"].as_str().unwrap());
    let goal = c.created(
        &live.owner,
        &format!("{base}/goals"),
        &json!({ "title": "G" }),
    );
    let epic = c.created(
        &live.owner,
        &format!("{base}/epics"),
        &json!({ "goal_id": goal["id"], "title": "E" }),
    );
    let tasks = (0..count)
        .map(|i| {
            let task = c.created(
                &live.owner,
                &format!("{base}/tasks"),
                &json!({ "epic_id": epic["id"], "title": format!("T{i}"), "type_key": "code" }),
            );
            task["id"].as_str().unwrap().to_string()
        })
        .collect();
    Board {
        base,
        epic: epic["id"].as_str().unwrap().to_string(),
        tasks,
    }
}

/// Executes `task` as `agent` through to a pending submission.
pub fn execute(c: &Client, agent: &Agent, base: &str, task: &Value) -> Result<(), Reply> {
    let id = task["id"].as_str().unwrap();
    let grant = c.post(
        &agent.token,
        &format!("{base}/tasks/{id}/claims"),
        &[if_match(task)],
        &json!({ "phase": "execute" }),
    );
    if grant.status != 201 {
        return Err(grant);
    }
    finish(c, agent, base, &grant.body);
    Ok(())
}

/// Files a finding under the execute `grant` and reports success.
pub fn finish(c: &Client, agent: &Agent, base: &str, grant: &Value) {
    let finding = c.created(
        &agent.token,
        &format!("{base}/documents"),
        &json!({
            "owner_kind": "task",
            "owner_id": grant["claim"]["task_id"],
            "kind": "finding",
            "title": "Findings",
            "body": "done",
            "links": [],
        }),
    );
    let claim = grant["claim"]["id"].as_str().unwrap();
    let report = c.post(
        &agent.token,
        &format!("{base}/claims/{claim}/report"),
        &[lease(grant)],
        &json!({
            "outcome": "succeeded",
            "summary": "done",
            "document_revision_ids": [finding["latest_revision_id"]],
            "links": [],
        }),
    );
    assert_eq!(report.status, 201, "report: {}", report.body);
}

/// Claims the review of `submission` as `agent` and approves it.
pub fn review(c: &Client, agent: &Agent, base: &str, submission: &Value) -> Result<(), Reply> {
    let task_id = submission["task_id"].as_str().unwrap();
    let reply = c.send(
        &agent.token,
        "GET",
        &format!("{base}/tasks/{task_id}"),
        &[],
        None,
    );
    if reply.status != 200 {
        return Err(reply);
    }
    let grant = c.post(
        &agent.token,
        &format!("{base}/tasks/{task_id}/claims"),
        &[if_match(&reply.body)],
        &json!({ "phase": "review", "submission_id": submission["id"] }),
    );
    if grant.status != 201 {
        return Err(grant);
    }
    let decided = c.post(
        &agent.token,
        &format!(
            "{base}/submissions/{}/reviews",
            submission["id"].as_str().unwrap()
        ),
        &[if_match(submission), lease(&grant.body)],
        &json!({
            "decision": "approve",
            "reason": "checked",
            "claim_id": grant.body["claim"]["id"],
        }),
    );
    assert_eq!(decided.status, 201, "review: {}", decided.body);
    Ok(())
}
