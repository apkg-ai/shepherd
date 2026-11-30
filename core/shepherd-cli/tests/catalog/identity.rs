use std::path::PathBuf;

use serde_json::json;

use crate::common::{World, id, key};

pub struct Agent {
    pub token: PathBuf,
    pub id: String,
}

/// Health, principal, an issued agent and a browser session.
pub async fn open(w: &World) -> Agent {
    let health = w.cmd("api getHealth").await.json();
    assert_eq!(health["status"], "pass");
    let owner = w.cmd("api getPrincipal").await.json();
    assert_eq!(owner["kind"], "human");

    let token = w.path("agent.token");
    let label = w.body(&json!({ "label": "sweeper" }));
    let issued = w
        .cmd(&format!(
            "api createAgent --body-file {label} --output {}",
            token.display()
        ))
        .await
        .json();
    let agent = w.cmd_as(&token, "api getPrincipal").await.json();
    assert_eq!(agent["id"], issued["actor"]["id"]);
    let agents = w.cmd("api listAgents").await.json();
    assert!(agents["items"].as_array().unwrap().contains(&agent));

    let owner_token = std::fs::read_to_string(w.owner_token()).unwrap();
    let login = w.body(&json!({ "owner_token": owner_token.trim_end() }));
    let csrf = w.path("csrf");
    let session = w
        .cmd(&format!(
            "api createBrowserSession --body-file {login} --output {}",
            csrf.display()
        ))
        .await
        .json();
    assert_eq!(session["actor"]["id"], owner["id"]);
    assert!(!std::fs::read_to_string(&csrf).unwrap().trim().is_empty());
    // A bearer caller holds no session cookie, so its session is never found.
    let csrf = w.path("csrf");
    w.cmd(&format!(
        "api getBrowserSession --output {}",
        csrf.display()
    ))
    .await
    .problem(4);
    assert!(!csrf.exists());
    w.cmd("api deleteBrowserSession").await.problem(4);

    Agent {
        token,
        id: id(&agent),
    }
}

pub async fn close(w: &World, agent: &Agent) {
    let ack = w
        .cmd(&format!(
            "api revokeAgent --agent-id {} --body-file {} --idempotency-key {}",
            agent.id,
            w.reason("rotation"),
            key()
        ))
        .await
        .json();
    assert_eq!(ack["ok"], true);
    let problem = w.cmd_as(&agent.token, "api getPrincipal").await.problem(3);
    assert_eq!(problem["code"], "unauthenticated");
}
