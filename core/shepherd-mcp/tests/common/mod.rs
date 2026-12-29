// Shared MCP test world; each integration binary uses its own subset.
#![allow(dead_code)]

mod flow;
pub mod mcp;

use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use shepherd_client::{CallOptions, Client, PageQuery};
use shepherd_server::testing::{LiveServer, Relay};
use tempfile::TempDir;
use uuid::Uuid;

pub use mcp::Mcp;

/// A live daemon, an owner client and a scratch directory for agent token files.
pub struct World {
    pub server: LiveServer,
    /// Present when the daemon is reached through a [`Relay`].
    pub relay: Option<Relay>,
    pub owner: Client,
    pub scratch: TempDir,
    files: AtomicUsize,
}

/// A registered agent and its 0600 token file.
pub struct Agent {
    pub token: PathBuf,
    pub id: Uuid,
}

impl World {
    pub async fn start() -> Self {
        Self::with(LiveServer::spawn().await, None)
    }

    /// The daemon behind a relay whose replies the test can lose or hold back.
    pub async fn relayed() -> Self {
        let (server, relay) = LiveServer::spawn_relayed().await;
        Self::with(server, Some(relay))
    }

    fn with(server: LiveServer, relay: Option<Relay>) -> Self {
        let owner = Client::from_token_file(&server.base_url, &server.owner_token_path).unwrap();
        Self {
            server,
            relay,
            owner,
            scratch: tempfile::tempdir().unwrap(),
            files: AtomicUsize::new(0),
        }
    }

    pub fn url(&self) -> &str {
        &self.server.base_url
    }

    pub fn relay(&self) -> &Relay {
        self.relay.as_ref().expect("a relayed world")
    }

    /// Waits until the relay holds the replies of `calls` calls.
    pub async fn stalled(&self, calls: usize) {
        tokio::time::timeout(Duration::from_secs(30), self.relay().stalled(calls))
            .await
            .expect("the stalled calls reach the daemon within 30s");
    }

    /// A fresh, not yet existing scratch path ending in `name`.
    pub fn path(&self, name: &str) -> PathBuf {
        let n = self.files.fetch_add(1, Ordering::Relaxed);
        self.scratch.path().join(format!("{n}-{name}"))
    }

    /// Writes `contents` to a fresh scratch file with exactly the given mode.
    pub fn file(&self, name: &str, contents: &str, mode: u32) -> PathBuf {
        let path = self.path(name);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&path)
            .unwrap();
        // The umask narrows the creation mode; a deliberately shared fixture must stay shared.
        file.set_permissions(Permissions::from_mode(mode)).unwrap();
        file.write_all(contents.as_bytes()).unwrap();
        path
    }

    /// The owner registers an agent; its token goes to a private file.
    pub async fn agent(&self, label: &str) -> Agent {
        let issued = self
            .owner
            .create_agent(&typed(json!({ "label": label })))
            .await
            .unwrap();
        Agent {
            token: self.file(&format!("{label}.token"), issued.token.expose(), 0o600),
            id: issued.actor.id,
        }
    }

    /// A `shepherd-mcp` for `agent` after the legacy `initialize` handshake.
    pub async fn mcp(&self, agent: &Agent) -> Mcp {
        Mcp::legacy(self.url(), &agent.token).await.0
    }

    /// The same agent's REST client, for comparing an MCP outcome with a direct call.
    pub fn rest(&self, agent: &Agent) -> Client {
        Client::from_token_file(self.url(), &agent.token).unwrap()
    }

    /// A project with the given settings, one goal and one epic.
    pub async fn project(&self, settings: Value) -> Seed {
        let project = self
            .owner
            .create_project(
                &typed(json!({ "name": "P", "settings": settings })),
                &keyed(),
            )
            .await
            .unwrap();
        let goal = self
            .owner
            .create_goal(project.id, &typed(json!({ "title": "G" })), &keyed())
            .await
            .unwrap();
        let epic = self
            .owner
            .create_epic(
                project.id,
                &typed(json!({ "goal_id": goal.id, "title": "E" })),
                &keyed(),
            )
            .await
            .unwrap();
        Seed {
            project: project.id,
            goal: goal.id,
            epic: epic.id,
        }
    }

    /// A project without planning or proposals; work is reviewed by a human.
    pub async fn seed(&self) -> (Seed, Uuid) {
        let seed = self
            .project(json!({
                "proposal_gate": false,
                "planning_required": false,
                "plan_review": "human",
                "work_review": "human",
                "memory": true,
            }))
            .await;
        let task = self
            .task(&seed, json!({ "title": "T", "type_key": "code" }))
            .await;
        (seed, task)
    }

    /// The owner adds a task to the seed's epic; `fields` complete the TaskCreate body.
    pub async fn task(&self, seed: &Seed, mut fields: Value) -> Uuid {
        fields["epic_id"] = json!(seed.epic);
        self.owner
            .create_task(seed.project, &typed(fields), &keyed())
            .await
            .unwrap()
            .id
    }

    /// The task as the owner reads it.
    pub async fn get_task(&self, project: Uuid, task: Uuid) -> Value {
        to_json(self.owner.get_task(project, task).await.unwrap())
    }

    /// The project's history, newest first; a refused call leaves it unchanged.
    pub async fn history(&self, project: Uuid) -> Value {
        to_json(
            self.owner
                .list_history(project, &Default::default())
                .await
                .unwrap(),
        )
    }

    pub async fn sessions(&self, project: Uuid, task: Uuid) -> Vec<Value> {
        let page = self
            .owner
            .list_task_sessions(project, task, &PageQuery::default())
            .await
            .unwrap();
        to_json(page)["items"].as_array().unwrap().clone()
    }
}

pub struct Seed {
    pub project: Uuid,
    pub goal: Uuid,
    pub epic: Uuid,
}

/// A contract type from JSON, so tests read like the wire.
#[track_caller]
pub fn typed<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

pub fn to_json(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

pub fn keyed() -> CallOptions {
    CallOptions::new().idempotency_key(key())
}

pub fn key() -> Uuid {
    Uuid::new_v4()
}

#[track_caller]
pub fn uuid(resource: &Value) -> Uuid {
    resource["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no id in {resource}"))
        .parse()
        .unwrap()
}

#[track_caller]
pub fn revision(resource: &Value) -> u64 {
    resource["revision"]
        .as_u64()
        .unwrap_or_else(|| panic!("no revision in {resource}"))
}

/// The contract and the adapter map, as the repository holds them.
pub fn contract() -> Value {
    read_json("openapi/shepherd.yaml")
}

pub fn adapter_map() -> Value {
    read_json("plan/contracts/adapter-map.json")
}

pub fn samples() -> Value {
    read_json("plan/examples/operations.json")
}

fn read_json(relative: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}
