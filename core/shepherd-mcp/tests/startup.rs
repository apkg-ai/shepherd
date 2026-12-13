//! Credential and daemon checks that run before the server reads its first frame.

mod common;

use std::path::Path;

use common::mcp::{Exit, refused};
use common::{World, keyed, typed};
use serde_json::json;

#[track_caller]
fn refusal(exit: &Exit, code: i32, says: &str) {
    assert_eq!(exit.code, code, "{exit:?}");
    assert_eq!(exit.stdout, "", "no frame is written by a refused start");
    assert!(exit.stderr.starts_with("shepherd-mcp: "), "{exit:?}");
    assert!(exit.stderr.contains(says), "{exit:?}");
    assert_eq!(exit.stderr.lines().count(), 1, "{exit:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn owner_token_is_refused_at_startup() {
    let w = World::start().await;
    let exit = refused(w.url(), &w.server.owner_token_path).await;
    refusal(&exit, 3, "belongs to the owner");
}

#[tokio::test(flavor = "multi_thread")]
async fn revoked_agent_is_refused_at_startup() {
    let w = World::start().await;
    let agent = w.agent("former").await;
    w.owner
        .revoke_agent(agent.id, &typed(json!({ "reason": "rotated" })), &keyed())
        .await
        .unwrap();
    let exit = refused(w.url(), &agent.token).await;
    assert_eq!(exit.code, 3, "{exit:?}");
    assert_eq!(exit.stdout, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn relative_or_shared_token_file_is_refused() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let relative = Path::new(agent.token.file_name().unwrap());
    refusal(&refused(w.url(), relative).await, 2, "absolute path");

    let token = std::fs::read_to_string(&agent.token).unwrap();
    let shared = w.file("shared.token", &token, 0o644);
    let exit = refused(w.url(), &shared).await;
    refusal(&exit, 2, "client usage error");
    assert!(!exit.stderr.contains(token.trim()), "{exit:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn unreachable_or_remote_daemon_refuses_startup() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let exit = refused(&format!("http://127.0.0.1:{closed}"), &agent.token).await;
    refusal(&exit, 6, "transport failure");

    let exit = refused("http://example.test:7437", &agent.token).await;
    refusal(&exit, 2, "client usage error");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_in_diagnostic_mode_refuses_startup() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let diagnostic = shepherd_server::testing::spawn_diagnostic("migration failed").await;
    let exit = refused(&diagnostic, &agent.token).await;
    refusal(&exit, 7, "503");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_serving_diagnostic_reads_refuses_startup() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let diagnostic = w.server.serve_diagnostic("dangling reference").await;
    let exit = refused(&diagnostic, &agent.token).await;
    refusal(&exit, 7, "diagnostic-only mode");
}
