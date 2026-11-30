//! Work-loop steps as an agent takes them through MCP, and the owner's human gates.

use serde_json::{Value, json};
use shepherd_client::ListSubmissionsQuery;
use uuid::Uuid;

use super::mcp::Outcome;
use super::{Mcp, World, key, keyed, revision, to_json, typed, uuid};

impl Mcp {
    pub async fn get(&mut self, tool: &str, arguments: Value) -> Value {
        self.call(tool, arguments).await.ok()
    }

    pub async fn task(&mut self, project: Uuid, task: Uuid) -> Value {
        self.get(
            "shepherd_get_task",
            json!({ "project_id": project, "task_id": task }),
        )
        .await
    }

    /// Whether `task` is offered in `phase` by `shepherd_list_work`.
    pub async fn offered(&mut self, project: Uuid, task: Uuid, phase: &str) -> bool {
        let page = self
            .get(
                "shepherd_list_work",
                json!({ "project_id": project, "phase": phase }),
            )
            .await;
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| uuid(item) == task)
    }

    /// The claim arguments against the task's current revision, with a fresh key; `extra` adds fields.
    pub async fn claim_args(
        &mut self,
        project: Uuid,
        task: Uuid,
        phase: &str,
        extra: Value,
    ) -> Value {
        let current = self.task(project, task).await;
        let mut arguments = json!({
            "project_id": project,
            "task_id": task,
            "phase": phase,
            "expected_revision": revision(&current),
            "idempotency_key": key(),
        });
        for (name, value) in extra.as_object().into_iter().flatten() {
            arguments[name] = value.clone();
        }
        arguments
    }

    pub async fn claim(&mut self, project: Uuid, task: Uuid, phase: &str, extra: Value) -> Outcome {
        let arguments = self.claim_args(project, task, phase, extra).await;
        self.call("shepherd_claim_task", arguments).await
    }

    /// A task document of `kind`; returns its first revision's id.
    pub async fn document(&mut self, project: Uuid, task: Uuid, kind: &str, body: &str) -> String {
        let document = self
            .get(
                "shepherd_create_document",
                json!({
                    "project_id": project,
                    "idempotency_key": key(),
                    "owner_kind": "task",
                    "owner_id": task,
                    "kind": kind,
                    "title": kind,
                    "body": body,
                    "links": [],
                }),
            )
            .await;
        document["latest_revision_id"].as_str().unwrap().to_string()
    }

    /// Writes a plan, selects it for the task and reports the planning claim with it.
    pub async fn plan(&mut self, project: Uuid, task: Uuid, claim: Uuid) -> String {
        let plan = self.document(project, task, "plan", "Steps").await;
        let current = self.task(project, task).await;
        self.get(
            "shepherd_select_task_plan",
            json!({
                "project_id": project,
                "task_id": task,
                "expected_revision": revision(&current),
                "idempotency_key": key(),
                "document_revision_id": plan,
            }),
        )
        .await;
        self.get(
            "shepherd_report_claim",
            json!({
                "project_id": project,
                "claim_id": claim,
                "idempotency_key": key(),
                "outcome": "succeeded",
                "summary": "Planned",
                "document_revision_ids": [plan],
                "links": [],
            }),
        )
        .await;
        plan
    }

    /// The report of a successful execution, proven by a handoff document.
    pub async fn handoff_args(&mut self, project: Uuid, task: Uuid, claim: Uuid) -> Value {
        let handoff = self
            .document(project, task, "handoff", "Implemented and tested")
            .await;
        json!({
            "project_id": project,
            "claim_id": claim,
            "idempotency_key": key(),
            "outcome": "succeeded",
            "summary": "done",
            "document_revision_ids": [handoff],
            "links": [],
        })
    }

    pub async fn handoff(&mut self, project: Uuid, task: Uuid, claim: Uuid) -> Value {
        let arguments = self.handoff_args(project, task, claim).await;
        self.get("shepherd_report_claim", arguments).await
    }
}

impl World {
    /// The one pending submission of `task`.
    pub async fn pending(&self, project: Uuid, task: Uuid) -> Value {
        let query = ListSubmissionsQuery {
            task_id: Some(task),
            status: Some(typed(json!("pending"))),
            ..Default::default()
        };
        let page = to_json(self.owner.list_submissions(project, &query).await.unwrap());
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{page}");
        items[0].clone()
    }

    /// The owner approves human-reviewed work.
    pub async fn approve(&self, project: Uuid, submission: &Value) {
        let review = self
            .owner
            .review_submission(
                project,
                uuid(submission),
                &typed(json!({ "decision": "approve", "reason": "Verified" })),
                &keyed().if_match(revision(submission)),
            )
            .await
            .unwrap();
        assert_eq!(to_json(review)["decision"], "approve");
    }
}
