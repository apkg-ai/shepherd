use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use crate::common::World;

pub const ORIGIN: &str = "http://127.0.0.1:7437";

/// A project holding a resource in the state each owner-only command needs, so
/// the owner could perform every request the sweep sends.
pub struct Seeded {
    pub project: String,
    pub spare_project: String,
    pub goal: String,
    pub spare_goal: String,
    pub epic: String,
    pub proposed_epic: String,
    pub blocked_epic: String,
    pub empty_epic: String,
    pub cancel_epic: String,
    pub cancelled_epic: String,
    pub task: String,
    pub second_task: String,
    pub proposed_task: String,
    pub blocked_task: String,
    pub cancel_task: String,
    pub cancelled_task: String,
    pub waivable_task: String,
    pub task_type: String,
    pub dependency: String,
    pub document: String,
    pub revision: String,
    pub claim: String,
    pub submission: String,
    pub spare_agent: String,
    pub agent: String,
    pub revoked: String,
    pub export: Value,
}

impl Seeded {
    /// Path parameters for `operation`: the shared resources, or the one in the
    /// state an owner-only command accepts.
    pub fn path_parameters(&self, operation: &str) -> Vec<(&'static str, String)> {
        let epic = match operation {
            "acceptEpic" => &self.proposed_epic,
            "unblockEpic" => &self.blocked_epic,
            "completeEpic" => &self.empty_epic,
            "cancelEpic" => &self.cancel_epic,
            "archiveEpic" => &self.cancelled_epic,
            _ => &self.epic,
        };
        let task = match operation {
            "acceptTask" => &self.proposed_task,
            "unblockTask" => &self.blocked_task,
            "cancelTask" => &self.cancel_task,
            "archiveTask" => &self.cancelled_task,
            "waiveTask" => &self.waivable_task,
            _ => &self.task,
        };
        let project = match operation {
            "archiveProject" => &self.spare_project,
            _ => &self.project,
        };
        let goal = match operation {
            "archiveGoal" => &self.spare_goal,
            _ => &self.goal,
        };
        vec![
            ("project_id", project.clone()),
            ("goal_id", goal.clone()),
            ("epic_id", epic.clone()),
            ("task_id", task.clone()),
            ("type_id", self.task_type.clone()),
            ("dependency_id", self.dependency.clone()),
            ("document_id", self.document.clone()),
            ("revision_id", self.revision.clone()),
            ("claim_id", self.claim.clone()),
            ("submission_id", self.submission.clone()),
            ("agent_id", self.spare_agent.clone()),
        ]
    }
}

pub async fn owner_post(w: &World, path: &str, body: Value) -> Value {
    let request = w.owner(Method::POST, path).idempotency();
    let (status, _, value) = request.json(body).send(&w.app).await;
    assert!(status.is_success(), "{path}: {status} {value}");
    value
}

/// An owner command on `target`'s route, at its current revision.
async fn owner_command(w: &World, path: &str, target: &Value, body: Value) -> Value {
    let revision = target["revision"].as_i64().unwrap();
    let request = w.owner(Method::POST, path).idempotency().if_match(revision);
    let (status, _, value) = request.json(body).send(&w.app).await;
    assert!(status.is_success(), "{path}: {status} {value}");
    value
}

pub async fn owner_get(w: &World, path: &str) -> Value {
    let (status, _, value) = w.owner(Method::GET, path).send(&w.app).await;
    assert_eq!(status, StatusCode::OK, "{path}: {value}");
    value
}

fn id(value: &Value) -> String {
    value["id"].as_str().unwrap().to_string()
}

async fn create_agent(w: &World, label: &str) -> (String, String) {
    let value = owner_post(w, "/api/v1/agents", json!({ "label": label })).await;
    (
        value["actor"]["id"].as_str().unwrap().to_string(),
        value["token"].as_str().unwrap().to_string(),
    )
}

async fn as_agent(w: &World, token: &str, path: &str, body: Value) -> Value {
    let (status, _, value) = w
        .req(Method::POST, path)
        .bearer(token)
        .idempotency()
        .json(body)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{path}: {value}");
    value
}

pub async fn seed(w: &World) -> Seeded {
    // Memory off: the seeded board is not about the memory task.
    let project = id(&owner_post(
        w,
        "/api/v1/projects",
        json!({
            "name": "P",
            "settings": {
                "proposal_gate": true,
                "planning_required": false,
                "plan_review": "human",
                "work_review": "human",
                "memory": false
            }
        }),
    )
    .await);
    let spare_project = id(&owner_post(w, "/api/v1/projects", json!({ "name": "Spare" })).await);
    let base = format!("/api/v1/projects/{project}");
    let goals = format!("{base}/goals");
    let goal = id(&owner_post(w, &goals, json!({ "title": "G" })).await);
    let spare_goal = id(&owner_post(w, &goals, json!({ "title": "Spare" })).await);

    let epic_in = |title: &str| json!({ "goal_id": goal, "title": title });
    let epics = format!("{base}/epics");
    let epic = id(&owner_post(w, &epics, epic_in("E")).await);
    let empty_epic = id(&owner_post(w, &epics, epic_in("Empty")).await);
    let cancel_epic = id(&owner_post(w, &epics, epic_in("Cancel me")).await);
    let blocked = owner_post(w, &epics, epic_in("Blocked")).await;
    let blocked_epic = id(&blocked);
    let reason = json!({ "reason": "seeded" });
    owner_command(
        w,
        &format!("{epics}/{blocked_epic}/block"),
        &blocked,
        reason.clone(),
    )
    .await;
    let cancelled = owner_post(w, &epics, epic_in("Cancelled")).await;
    let cancelled_epic = id(&cancelled);
    owner_command(
        w,
        &format!("{epics}/{cancelled_epic}/cancel"),
        &cancelled,
        reason.clone(),
    )
    .await;

    let tasks = format!("{base}/tasks");
    let task_in = |title: &str| json!({ "epic_id": epic, "title": title, "type_key": "code" });
    let task = id(&owner_post(w, &tasks, task_in("T")).await);
    let second_task = id(&owner_post(w, &tasks, task_in("T2")).await);
    let cancel_task = id(&owner_post(w, &tasks, task_in("Cancel me")).await);
    let blocked = owner_post(w, &tasks, task_in("Blocked")).await;
    let blocked_task = id(&blocked);
    owner_command(
        w,
        &format!("{tasks}/{blocked_task}/block"),
        &blocked,
        reason.clone(),
    )
    .await;
    let mut cancelled_tasks = Vec::new();
    for title in ["Cancelled", "Waivable"] {
        let created = owner_post(w, &tasks, task_in(title)).await;
        owner_command(
            w,
            &format!("{tasks}/{}/cancel", id(&created)),
            &created,
            reason.clone(),
        )
        .await;
        cancelled_tasks.push(id(&created));
    }
    let task_type = id(&owner_post(
        w,
        &format!("{base}/task-types"),
        json!({ "key": "spike", "label": "Spike" }),
    )
    .await);
    let dependency = id(&owner_post(
        w,
        &format!("{base}/dependencies"),
        json!({ "level": "task", "dependent_id": second_task, "prerequisite_id": task }),
    )
    .await);

    let (spare_agent, _) = create_agent(w, "spare").await;
    let (revoked_id, revoked) = create_agent(w, "revoked").await;
    owner_post(
        w,
        &format!("/api/v1/agents/{revoked_id}/revoke"),
        reason.clone(),
    )
    .await;
    let (_, agent) = create_agent(w, "agent").await;
    let proposed_epic = id(&as_agent(w, &agent, &epics, epic_in("Proposed")).await);
    let proposed_task = id(&as_agent(w, &agent, &tasks, task_in("Proposed")).await);

    let current = owner_get(w, &format!("{tasks}/{task}")).await;
    let (status, _, grant) = w
        .req(Method::POST, &format!("{tasks}/{task}/claims"))
        .bearer(&agent)
        .idempotency()
        .if_match(current["revision"].as_i64().unwrap())
        .json(json!({ "phase": "execute" }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{grant}");
    let finding = as_agent(
        w,
        &agent,
        &format!("{base}/documents"),
        json!({
            "owner_kind": "task",
            "owner_id": task,
            "kind": "finding",
            "title": "Findings",
            "body": "what was learned",
            "links": [],
        }),
    )
    .await;
    let claim = grant["claim"]["id"].as_str().unwrap().to_string();
    let revision = finding["latest_revision_id"].as_str().unwrap().to_string();
    let (status, _, session) = w
        .req(Method::POST, &format!("{base}/claims/{claim}/report"))
        .bearer(&agent)
        .idempotency()
        .header("x-lease-token", grant["lease_token"].as_str().unwrap())
        .json(json!({
            "outcome": "succeeded",
            "summary": "done",
            "document_revision_ids": [revision],
            "links": [],
        }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{session}");
    let pending = owner_get(w, &format!("{base}/submissions?status=pending")).await;
    let submission = id(&pending["items"][0]);

    let (status, bytes) = w
        .owner(Method::GET, &format!("{base}/export"))
        .send_raw(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    let export = serde_json::from_slice(&bytes).unwrap();

    let [cancelled_task, waivable_task] = cancelled_tasks.try_into().unwrap();
    Seeded {
        project,
        spare_project,
        goal,
        spare_goal,
        epic,
        proposed_epic,
        blocked_epic,
        empty_epic,
        cancel_epic,
        cancelled_epic,
        task,
        second_task,
        proposed_task,
        blocked_task,
        cancel_task,
        cancelled_task,
        waivable_task,
        task_type,
        dependency,
        document: id(&finding),
        revision,
        claim,
        submission,
        spare_agent,
        agent,
        revoked,
        export,
    }
}

pub struct BrowserLogin {
    pub cookie: String,
    pub csrf: String,
}

pub async fn browser_login(w: &World) -> BrowserLogin {
    let (status, headers, body) = w
        .req(Method::POST, "/api/v1/session")
        .header("origin", ORIGIN)
        .json(json!({ "owner_token": w.owner_token }))
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
    BrowserLogin {
        cookie: set_cookie.split(';').next().unwrap().to_string(),
        csrf: body["csrf_token"].as_str().unwrap().to_string(),
    }
}
