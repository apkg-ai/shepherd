use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use crate::daemon::{Daemon, KillOnDrop, private_dir, spawn_daemon, ui_dir, wait_for_exit};

pub struct Reply {
    pub status: u16,
    pub body: Value,
}

impl Reply {
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or_default()
    }
}

/// A blocking JSON client for the daemon process, one connection per call.
#[derive(Clone)]
pub struct Client {
    pub addr: String,
}

impl Client {
    pub fn send(
        &self,
        token: &str,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&Value>,
    ) -> Reply {
        self.try_send(token, method, path, headers, body)
            .unwrap_or_else(|err| panic!("{method} {path}: {err}"))
    }

    /// Like [`Client::send`], but a lost connection is an error: the outcome is unknown.
    pub fn try_send(
        &self,
        token: &str,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&Value>,
    ) -> std::io::Result<Reply> {
        let mut head = format!("{method} {path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\n");
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        let text = body.map(Value::to_string).unwrap_or_default();
        if body.is_some() {
            head.push_str("Content-Type: application/json\r\n");
        }
        let raw = exchange(&self.addr, &head, &text)?;
        let status = raw
            .split(' ')
            .nth(1)
            .and_then(|code| code.parse().ok())
            .ok_or_else(|| std::io::Error::other(format!("no status line: {raw:?}")))?;
        let payload = raw.split_once("\r\n\r\n").map_or("", |(_, rest)| rest);
        Ok(Reply {
            status,
            body: serde_json::from_str(payload).unwrap_or(Value::Null),
        })
    }

    pub fn get(&self, token: &str, path: &str) -> Value {
        let reply = self.send(token, "GET", path, &[], None);
        assert_eq!(reply.status, 200, "GET {path}: {}", reply.body);
        reply.body
    }

    /// A POST command under a fresh Idempotency-Key.
    pub fn post(&self, token: &str, path: &str, headers: &[(&str, String)], body: &Value) -> Reply {
        self.post_keyed(token, path, &new_key(), headers, body)
    }

    pub fn post_keyed(
        &self,
        token: &str,
        path: &str,
        key: &str,
        headers: &[(&str, String)],
        body: &Value,
    ) -> Reply {
        let mut all = vec![("Idempotency-Key", key.to_string())];
        all.extend(headers.iter().cloned());
        self.send(token, "POST", path, &all, Some(body))
    }

    pub fn created(&self, token: &str, path: &str, body: &Value) -> Value {
        let reply = self.post(token, path, &[], body);
        assert_eq!(reply.status, 201, "POST {path}: {}", reply.body);
        reply.body
    }
}

/// One request on its own connection, read until the daemon closes it.
pub fn exchange(addr: &str, head: &str, body: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    write!(
        stream,
        "{head}Host: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

pub fn new_key() -> String {
    Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string()
}

pub fn if_match(resource: &Value) -> (&'static str, String) {
    (
        "If-Match",
        format!("\"{}\"", resource["revision"].as_i64().unwrap()),
    )
}

pub fn lease(grant: &Value) -> (&'static str, String) {
    (
        "X-Lease-Token",
        grant["lease_token"].as_str().unwrap().to_string(),
    )
}

/// A daemon process whose output is drained, so its per-request log lines
/// never fill the pipe and stall it.
pub struct Process {
    pub child: KillOnDrop,
    pub output: Arc<Mutex<String>>,
}

impl Process {
    pub fn spawn(data: &Path, ui: &Path, home: &Path) -> (Self, String) {
        let Daemon {
            mut child,
            addr,
            stdout,
        } = spawn_daemon(data, ui, home, &[]);
        let output = Arc::new(Mutex::new(String::new()));
        let stderr = BufReader::new(child.0.stderr.take().unwrap()).lines();
        for lines in [
            Box::new(stdout) as Box<dyn Iterator<Item = _> + Send>,
            Box::new(stderr),
        ] {
            let sink = output.clone();
            std::thread::spawn(move || {
                for line in lines.map_while(Result::ok) {
                    let mut sink = sink.lock().unwrap();
                    sink.push_str(&line);
                    sink.push('\n');
                }
            });
        }
        (Self { child, output }, addr)
    }

    pub fn terminate(mut self) -> ExitStatus {
        let pid = self.child.0.id().to_string();
        let signalled = Command::new("kill").args(["-TERM", &pid]).status().unwrap();
        assert!(signalled.success());
        wait_for_exit(&mut self.child.0, Duration::from_secs(10))
    }

    pub fn log(&self) -> String {
        self.output.lock().unwrap().clone()
    }
}

/// The built daemon on a private data directory that outlives restarts.
pub struct Live {
    pub data: TempDir,
    pub ui: TempDir,
    pub home: TempDir,
    pub process: Option<Process>,
    pub client: Client,
    pub owner: String,
}

impl Live {
    pub fn start() -> Self {
        let mut live = Self {
            data: private_dir(),
            ui: ui_dir(),
            home: tempfile::tempdir().unwrap(),
            process: None,
            client: Client {
                addr: String::new(),
            },
            owner: String::new(),
        };
        live.restart();
        live
    }

    pub fn restart(&mut self) {
        assert!(self.process.is_none(), "stop the daemon before restarting");
        let (process, addr) = Process::spawn(self.data.path(), self.ui.path(), self.home.path());
        self.client = Client { addr };
        self.owner = owner_token(self.data.path());
        self.process = Some(process);
    }

    /// SIGKILL: no drain, no checkpoint.
    pub fn kill(&mut self) {
        let mut process = self.process.take().expect("a running daemon");
        process.child.0.kill().unwrap();
        process.child.0.wait().unwrap();
    }

    /// SIGTERM, which must stop the daemon cleanly.
    pub fn stop(&mut self) {
        let process = self.process.take().expect("a running daemon");
        let log = process.log();
        let status = process.terminate();
        assert!(status.success(), "daemon exited with {status}:\n{log}");
    }
}

fn owner_token(data: &Path) -> String {
    std::fs::read_to_string(data.join("owner-token"))
        .unwrap()
        .trim()
        .to_string()
}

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
