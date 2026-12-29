//! The A18 negative table: one refusal per failure class, seeded and asked over
//! raw HTTP so an adapter's Problem is compared with the daemon's own answer.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use chrono::TimeDelta;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

use super::LiveServer;

/// What the daemon answered one request.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub body: Value,
}

/// One HTTP/1.1 exchange as `token`'s bearer, bypassing every client library.
pub async fn request(
    server: &LiveServer,
    token: &str,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Option<&Value>,
) -> Answer {
    let address = server.base_url.trim_start_matches("http://");
    let body = body.map(Value::to_string);
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\n\
         Connection: close\r\nContent-Length: {}\r\n",
        body.as_ref().map_or(0, String::len)
    );
    if body.is_some() {
        head.push_str("Content-Type: application/json\r\n");
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    head.push_str(body.as_deref().unwrap_or_default());
    let mut stream = TcpStream::connect(address).await.expect("reach the daemon");
    stream.write_all(head.as_bytes()).await.expect("send");
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .await
        .expect("read the reply");
    let (head, body) = reply.split_once("\r\n\r\n").expect("an HTTP reply");
    assert!(
        !head.to_ascii_lowercase().contains("chunked"),
        "a sized reply: {head}"
    );
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status line");
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).expect("a JSON body")
    };
    Answer { status, body }
}

/// An adapter passes the daemon's Problem through: everything but its request id.
#[track_caller]
pub fn same_problem(adapter: &Value, rest: &Value) {
    let strip = |problem: &Value| {
        let mut problem = problem.clone();
        let id = problem.as_object_mut().and_then(|p| p.remove("request_id"));
        assert!(
            id.is_some_and(|id| id.is_string()),
            "no request_id: {problem}"
        );
        problem
    };
    assert_eq!(strip(adapter), strip(rest), "adapter vs REST");
    assert_ne!(adapter["request_id"], rest["request_id"], "two requests");
}

fn new_key() -> String {
    Uuid::now_v7().to_string()
}

fn revision(resource: &Value) -> u64 {
    resource["revision"]
        .as_u64()
        .unwrap_or_else(|| panic!("no revision in {resource}"))
}

/// A registered agent, its bearer token and that token in a 0600 file.
pub struct Agent {
    pub id: String,
    pub token: String,
    pub token_file: PathBuf,
}

#[derive(Clone, Copy, Debug)]
pub enum Who {
    Producer,
    Other,
    Revoked,
}

/// One refusal every adapter must report exactly as REST does.
#[derive(Debug)]
pub struct Row {
    pub name: &'static str,
    pub who: Who,
    pub operation: &'static str,
    /// Path parameters, by their snake_case names.
    pub params: Vec<(&'static str, String)>,
    pub body: Option<Value>,
    pub if_match: Option<u64>,
    pub status: u16,
    pub code: &'static str,
}

/// An agent-reviewed project with work in each state the table refuses from.
pub struct Board {
    pub project: String,
    pub owner: String,
    pub producer: Agent,
    pub other: Agent,
    /// Registered and revoked once [`Board::revoke`] runs.
    pub revoked: Agent,
    /// Execution work nobody holds.
    pub open_task: String,
    /// Work the producer reported, pending agent review.
    pub produced_task: String,
    pub submission: String,
    /// Work the producer reported, pending the owner's review.
    pub human_task: String,
    pub human_submission: String,
    /// Execution work left for a lease an adapter takes itself.
    pub lease_task: String,
    files: TempDir,
}

impl Board {
    pub async fn seed(server: &LiveServer) -> Self {
        let owner = std::fs::read_to_string(&server.owner_token_path)
            .expect("the owner token")
            .trim()
            .to_string();
        let post = |path: String, body: Value| {
            let owner = owner.clone();
            async move {
                let headers = [("Idempotency-Key", new_key())];
                let answer = request(server, &owner, "POST", &path, &headers, Some(&body)).await;
                assert_eq!(answer.status, 201, "{path}: {:?}", answer.body);
                answer.body
            }
        };
        let settings = json!({
            "proposal_gate": false,
            "planning_required": false,
            "plan_review": "agent",
            "work_review": "agent",
            "memory": true,
        });
        let project = post(
            "/api/v1/projects".into(),
            json!({ "name": "Parity", "settings": settings }),
        )
        .await;
        let p = project["id"].as_str().unwrap().to_string();
        let goal = post(
            format!("/api/v1/projects/{p}/goals"),
            json!({ "title": "G" }),
        )
        .await;
        let epic = post(
            format!("/api/v1/projects/{p}/epics"),
            json!({ "goal_id": goal["id"], "title": "E" }),
        )
        .await;
        let mut tasks = Vec::new();
        for review in ["agent", "agent", "agent", "human"] {
            let body = json!({
                "epic_id": epic["id"],
                "title": "T",
                "type_key": "code",
                "work_review": review,
            });
            let task = post(format!("/api/v1/projects/{p}/tasks"), body).await;
            tasks.push(task["id"].as_str().unwrap().to_string());
        }
        let files = tempfile::tempdir().expect("a token directory");
        let mut agents = Vec::new();
        for label in ["producer", "other", "revoked"] {
            let issued = post("/api/v1/agents".into(), json!({ "label": label })).await;
            let token = issued["token"].as_str().unwrap().to_string();
            let token_file = files.path().join(format!("{label}.token"));
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&token_file)
                .and_then(|mut file| file.write_all(token.as_bytes()))
                .expect("write the token file");
            agents.push(Agent {
                id: issued["actor"]["id"].as_str().unwrap().to_string(),
                token,
                token_file,
            });
        }
        let [producer, other, revoked] = <[Agent; 3]>::try_from(agents).ok().unwrap();
        let mut board = Self {
            project: p,
            owner,
            producer,
            other,
            revoked,
            open_task: tasks[1].clone(),
            produced_task: tasks[0].clone(),
            submission: String::new(),
            human_task: tasks[3].clone(),
            human_submission: String::new(),
            lease_task: tasks[2].clone(),
            files,
        };
        board.submission = board.produce(server, &tasks[0]).await;
        board.human_submission = board.produce(server, &tasks[3]).await;
        board
    }

    pub fn agent(&self, who: Who) -> &Agent {
        match who {
            Who::Producer => &self.producer,
            Who::Other => &self.other,
            Who::Revoked => &self.revoked,
        }
    }

    pub async fn get(&self, server: &LiveServer, path: &str) -> Value {
        let answer = request(server, &self.owner, "GET", path, &[], None).await;
        assert_eq!(answer.status, 200, "{path}: {:?}", answer.body);
        answer.body
    }

    async fn task(&self, server: &LiveServer, task: &str) -> Value {
        let path = format!("/api/v1/projects/{}/tasks/{task}", self.project);
        self.get(server, &path).await
    }

    async fn submission(&self, server: &LiveServer, submission: &str) -> Value {
        let path = format!("/api/v1/projects/{}/submissions/{submission}", self.project);
        self.get(server, &path).await
    }

    /// The producer executes `task` to a pending submission and returns its id.
    async fn produce(&self, server: &LiveServer, task: &str) -> String {
        let p = &self.project;
        let token = &self.producer.token;
        let current = self.task(server, task).await;
        let headers = [
            ("Idempotency-Key", new_key()),
            ("If-Match", format!("\"{}\"", revision(&current))),
        ];
        let path = format!("/api/v1/projects/{p}/tasks/{task}/claims");
        let body = json!({ "phase": "execute" });
        let grant = request(server, token, "POST", &path, &headers, Some(&body)).await;
        assert_eq!(grant.status, 201, "{:?}", grant.body);
        let finding = json!({
            "owner_kind": "task",
            "owner_id": task,
            "kind": "finding",
            "title": "Findings",
            "body": "done",
            "links": [],
        });
        let path = format!("/api/v1/projects/{p}/documents");
        let headers = [("Idempotency-Key", new_key())];
        let document = request(server, token, "POST", &path, &headers, Some(&finding)).await;
        assert_eq!(document.status, 201, "{:?}", document.body);
        let report = json!({
            "outcome": "succeeded",
            "summary": "done",
            "document_revision_ids": [document.body["latest_revision_id"]],
            "links": [],
        });
        let claim = grant.body["claim"]["id"].as_str().unwrap();
        let path = format!("/api/v1/projects/{p}/claims/{claim}/report");
        let headers = [
            ("Idempotency-Key", new_key()),
            (
                "X-Lease-Token",
                grant.body["lease_token"].as_str().unwrap().to_string(),
            ),
        ];
        let session = request(server, token, "POST", &path, &headers, Some(&report)).await;
        assert_eq!(session.status, 201, "{:?}", session.body);
        let path = format!("/api/v1/projects/{p}/submissions?task_id={task}&status=pending");
        let pending = self.get(server, &path).await;
        pending["items"][0]["id"].as_str().unwrap().to_string()
    }

    /// The owner revokes [`Board::revoked`]; adapters that check credentials at
    /// startup are started first.
    pub async fn revoke(&self, server: &LiveServer) {
        let path = format!("/api/v1/agents/{}/revoke", self.revoked.id);
        let headers = [("Idempotency-Key", new_key())];
        let body = json!({ "reason": "parity" });
        let answer = request(server, &self.owner, "POST", &path, &headers, Some(&body)).await;
        assert_eq!(answer.status, 200, "{:?}", answer.body);
    }

    /// The table, with the revisions current now.
    pub async fn rows(&self, server: &LiveServer) -> Vec<Row> {
        let p = || ("project_id", self.project.clone());
        let open = self.task(server, &self.open_task).await;
        let produced = self.task(server, &self.produced_task).await;
        let submission = self.submission(server, &self.submission).await;
        let human = self.task(server, &self.human_task).await;
        vec![
            Row {
                name: "stale revision",
                who: Who::Other,
                operation: "claimTask",
                params: vec![p(), ("task_id", self.open_task.clone())],
                body: Some(json!({ "phase": "execute" })),
                if_match: Some(revision(&open) + 1),
                status: 412,
                code: "revision_conflict",
            },
            Row {
                name: "wrong actor",
                who: Who::Other,
                operation: "withdrawSubmission",
                params: vec![p(), ("submission_id", self.submission.clone())],
                body: Some(json!({ "reason": "not mine" })),
                if_match: Some(revision(&submission)),
                status: 403,
                code: "forbidden",
            },
            Row {
                name: "human-only review",
                who: Who::Other,
                operation: "claimTask",
                params: vec![p(), ("task_id", self.human_task.clone())],
                body: Some(json!({ "phase": "review", "submission_id": self.human_submission })),
                if_match: Some(revision(&human)),
                status: 403,
                code: "reviewer_policy",
            },
            Row {
                name: "missing resource",
                who: Who::Other,
                operation: "getTask",
                params: vec![p(), ("task_id", Uuid::now_v7().to_string())],
                body: None,
                if_match: None,
                status: 404,
                code: "not_found",
            },
            Row {
                name: "self-review",
                who: Who::Producer,
                operation: "claimTask",
                params: vec![p(), ("task_id", self.produced_task.clone())],
                body: Some(json!({ "phase": "review", "submission_id": self.submission })),
                if_match: Some(revision(&produced)),
                status: 403,
                code: "producer_cannot_review",
            },
            Row {
                name: "revoked token",
                who: Who::Revoked,
                operation: "getTask",
                params: vec![p(), ("task_id", self.open_task.clone())],
                body: None,
                if_match: None,
                status: 401,
                code: "unauthenticated",
            },
        ]
    }

    /// The row sent straight to the daemon.
    pub async fn answer(&self, server: &LiveServer, row: &Row) -> Answer {
        let (method, template) = match row.operation {
            "claimTask" => (
                "POST",
                "/api/v1/projects/{project_id}/tasks/{task_id}/claims",
            ),
            "withdrawSubmission" => (
                "POST",
                "/api/v1/projects/{project_id}/submissions/{submission_id}/withdraw",
            ),
            "getTask" => ("GET", "/api/v1/projects/{project_id}/tasks/{task_id}"),
            other => panic!("no route for {other}"),
        };
        let mut path = template.to_string();
        for (name, value) in &row.params {
            path = path.replace(&format!("{{{name}}}"), value);
        }
        let mut headers = Vec::new();
        if method == "POST" {
            headers.push(("Idempotency-Key", new_key()));
        }
        if let Some(revision) = row.if_match {
            headers.push(("If-Match", format!("\"{revision}\"")));
        }
        let token = &self.agent(row.who).token;
        request(server, token, method, &path, &headers, row.body.as_ref()).await
    }

    /// Renews `claim` with `lease` as the other agent.
    pub async fn renew(&self, server: &LiveServer, claim: &str, lease: &str) -> Answer {
        let path = format!("/api/v1/projects/{}/claims/{claim}/renew", self.project);
        let headers = [
            ("Idempotency-Key", new_key()),
            ("X-Lease-Token", lease.to_string()),
        ];
        let token = &self.other.token;
        request(server, token, "POST", &path, &headers, Some(&json!({}))).await
    }

    /// Everything a refusal must leave as it was.
    pub async fn state(&self, server: &LiveServer) -> Value {
        let p = &self.project;
        json!({
            "history": self.get(server, &format!("/api/v1/projects/{p}/history?limit=100")).await,
            "claims": self.get(server, &format!("/api/v1/projects/{p}/claims")).await,
        })
    }

    /// A scratch path beside the token files.
    pub fn path(&self, name: &str) -> PathBuf {
        self.files.path().join(name)
    }
}

/// Runs the clock past the longest lease, so a held lease no longer renews.
pub fn expire_leases(server: &LiveServer) {
    server.clock.advance(TimeDelta::seconds(901));
}

/// What renewing an expired lease answers through every interface.
pub const EXPIRED_LEASE: (u16, &str) = (409, "lease_invalid");
