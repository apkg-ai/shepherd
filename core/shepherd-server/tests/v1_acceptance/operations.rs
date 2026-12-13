use axum::http::Method;
use serde_json::{Value, json};

use crate::common::{load_spec, resolve_ref};
use crate::seeded::Seeded;

/// One contract operation, read from the served OpenAPI document.
pub struct Operation {
    pub id: String,
    pub method: Method,
    pub template: String,
    pub role: String,
    pub headers: Vec<String>,
    pub query: Vec<String>,
    pub has_body: bool,
}

impl Operation {
    pub fn is_public(&self) -> bool {
        self.role == "public"
    }

    pub fn mutates(&self) -> bool {
        !matches!(self.method, Method::GET | Method::HEAD)
    }

    pub fn needs(&self, header: &str) -> bool {
        self.headers.iter().any(|name| name == header)
    }
}

pub fn operations() -> Vec<Operation> {
    let spec = load_spec();
    let mut operations = Vec::new();
    for (template, item) in spec["paths"].as_object().unwrap() {
        let shared = item["parameters"].as_array().cloned().unwrap_or_default();
        for (method, op) in item.as_object().unwrap() {
            let Some(id) = op["operationId"].as_str() else {
                continue;
            };
            let mut parameters = shared.clone();
            parameters.extend(op["parameters"].as_array().cloned().unwrap_or_default());
            let required = |place: &str| -> Vec<String> {
                parameters
                    .iter()
                    .map(|p| match p["$ref"].as_str() {
                        Some(path) => resolve_ref(&spec, path).clone(),
                        None => p.clone(),
                    })
                    .filter(|p| p["in"] == place && p["required"] == true)
                    .map(|p| p["name"].as_str().unwrap().to_ascii_lowercase())
                    .collect()
            };
            operations.push(Operation {
                id: id.to_string(),
                method: Method::from_bytes(method.to_ascii_uppercase().as_bytes()).unwrap(),
                template: template.clone(),
                role: op["x-role"].as_str().unwrap().to_string(),
                headers: required("header"),
                query: required("query"),
                has_body: op.get("requestBody").is_some(),
            });
        }
    }
    let mut ids: Vec<&str> = operations.iter().map(|op| op.id.as_str()).collect();
    ids.sort_unstable();
    let mut frozen: Vec<&str> = include_str!("../../../../scripts/v1-operation-ids.txt")
        .lines()
        .collect();
    frozen.sort_unstable();
    assert_eq!(ids, frozen, "the sweep covers exactly the frozen inventory");
    operations
}

/// The operation's URL with every path parameter bound to a seeded resource.
pub fn url(op: &Operation, s: &Seeded) -> String {
    let mut url = op.template.clone();
    for (name, value) in s.path_parameters(&op.id) {
        url = url.replace(&format!("{{{name}}}"), &value);
    }
    assert!(!url.contains('{'), "{}: unbound parameter in {url}", op.id);
    let query: Vec<String> = op
        .query
        .iter()
        .map(|name| match name.as_str() {
            "phase" => "phase=execute".to_string(),
            other => panic!("{}: no sample value for query `{other}`", op.id),
        })
        .collect();
    if query.is_empty() {
        url
    } else {
        format!("{url}?{}", query.join("&"))
    }
}

/// A body the owner could send successfully; every operation with a request
/// body needs one, so a new operation fails here until it is covered.
pub fn body(op: &Operation, s: &Seeded) -> Option<Value> {
    if !op.has_body {
        return None;
    }
    let reason = json!({ "reason": "acceptance sweep" });
    Some(match op.id.as_str() {
        "createBrowserSession" => json!({ "owner_token": "not-a-token" }),
        "createAgent" => json!({ "label": "sweep" }),
        "createProject" => json!({ "name": "Sweep" }),
        "createGoal" => json!({ "title": "Sweep goal" }),
        "createEpic" => json!({ "goal_id": s.goal, "title": "Sweep epic" }),
        "createTask" => json!({ "epic_id": s.epic, "title": "Sweep task", "type_key": "code" }),
        "createTaskType" => json!({ "key": "sweep", "label": "Sweep" }),
        "createDependency" => json!({
            "level": "task",
            "dependent_id": s.cancel_task,
            "prerequisite_id": s.second_task,
        }),
        "createDocument" => json!({
            "owner_kind": "task",
            "owner_id": s.task,
            "kind": "note",
            "title": "Sweep",
            "body": "",
            "links": [],
        }),
        "createDocumentRevision" => json!({ "body": "swept", "links": [] }),
        "updateProject" | "updateGoal" | "updateEpic" | "updateTask" => {
            json!({ "description": "swept" })
        }
        "updateTaskType" => json!({ "label": "Swept" }),
        "acceptEpic" | "unblockEpic" | "acceptTask" | "unblockTask" | "releaseClaim"
        | "renewClaim" => json!({}),
        "revokeAgent" | "archiveProject" | "archiveGoal" | "archiveEpic" | "archiveTask"
        | "blockEpic" | "blockTask" | "cancelEpic" | "cancelTask" | "waiveTask"
        | "completeEpic" | "withdrawSubmission" => reason,
        "claimTask" => json!({ "phase": "execute" }),
        "reportClaim" => json!({
            "outcome": "succeeded",
            "summary": "swept",
            "document_revision_ids": [s.revision],
            "links": [],
        }),
        "selectTaskPlan" => json!({ "document_revision_id": s.revision }),
        "reviewSubmission" => json!({ "decision": "approve", "reason": "looks right" }),
        "importProject" => s.export.clone(),
        other => panic!("{other}: no sample body; add one so the sweep covers it"),
    })
}
