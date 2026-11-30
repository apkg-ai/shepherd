//! The MCP lifecycles over stdio: both handshakes, stdout purity, EOF and cancellation.

mod common;

use std::time::{Duration, Instant};

use common::mcp::{LEGACY, STATELESS};
use common::{Mcp, World, key, to_json};
use serde_json::{Value, json};
use shepherd_server::testing::Reply;

#[tokio::test(flavor = "multi_thread")]
async fn legacy_initialize_then_list_and_call() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let (mut mcp, init) = Mcp::legacy(w.url(), &agent.token).await;

    assert_eq!(init["protocolVersion"], LEGACY);
    assert_eq!(init["serverInfo"]["name"], "shepherd-mcp");
    assert_eq!(init["capabilities"], json!({ "tools": {} }), "tools only");
    let instructions = init["instructions"].as_str().unwrap();
    assert!(
        instructions.contains("shepherd_claim_task"),
        "{instructions}"
    );

    assert_eq!(mcp.tools().await.len(), 40);
    let got = mcp
        .call(
            "shepherd_get_task",
            json!({ "project_id": seed.project, "task_id": task }),
        )
        .await
        .ok();
    let rest = w.rest(&agent).get_task(seed.project, task).await.unwrap();
    assert_eq!(got, to_json(rest));

    let exit = mcp.close().await;
    assert_eq!(exit.code, 0, "{exit:?}");
    assert_eq!(exit.stdout, "");
    assert_eq!(exit.stderr, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn discover_then_stateless_list_and_call() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let mut mcp = Mcp::stateless(w.url(), &agent.token);

    let discovered = mcp.result("server/discover", json!({})).await;
    assert!(
        discovered["supportedVersions"]
            .as_array()
            .unwrap()
            .contains(&json!(STATELESS)),
        "{discovered}"
    );
    assert_eq!(discovered["capabilities"], json!({ "tools": {} }));

    let listed = mcp.result("tools/list", json!({})).await;
    assert_eq!(listed["tools"].as_array().unwrap().len(), 40);
    assert_eq!(listed["cacheScope"], "public", "{}", listed["cacheScope"]);
    assert!(listed["ttlMs"].as_u64().unwrap() > 0);
    let called = mcp
        .call(
            "shepherd_get_task",
            json!({ "project_id": seed.project, "task_id": task }),
        )
        .await;
    assert_eq!(called.0["resultType"], "complete");
    let rest = w.rest(&agent).get_task(seed.project, task).await.unwrap();
    assert_eq!(called.ok(), to_json(rest));
    assert_eq!(mcp.close().await.code, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_without_protocol_metadata_is_refused_until_one_has_it() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let mut mcp = Mcp::spawn(w.url(), &agent.token);
    let refused = mcp.request("tools/list", json!({})).await;
    assert_eq!(refused["error"]["code"], -32602, "{refused}");
    mcp.send_metadata();
    assert_eq!(mcp.tools().await.len(), 40);
    assert_eq!(mcp.close().await.code, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn stdout_carries_only_json_rpc_frames() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    mcp.tools().await;
    mcp.call(
        "shepherd_get_task",
        json!({ "project_id": seed.project, "task_id": task }),
    )
    .await
    .ok();
    mcp.call(
        "shepherd_claim_task",
        json!({ "project_id": seed.project, "task_id": task, "phase": "execute",
                "expected_revision": 99, "idempotency_key": key() }),
    )
    .await
    .problem("revision_conflict");
    mcp.call("shepherd_get_task", json!({ "project_id": "nope" }))
        .await
        .refused();
    mcp.request("tools/call", json!({ "name": "shepherd_accept_task" }))
        .await;
    let transcript = mcp.transcript.clone();
    let exit = mcp.close().await;

    assert_eq!((exit.code, exit.stdout.as_str()), (0, ""));
    assert_eq!(
        exit.stderr, "",
        "diagnostics never accompany a served session"
    );
    assert_eq!(transcript.len(), 6);
    for line in transcript {
        let frame: Value = serde_json::from_str(&line).unwrap();
        assert!(
            frame["id"].is_u64(),
            "only responses, no notifications: {line}"
        );
        assert!(!line.contains('\n'));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_tool_is_a_protocol_error() {
    let w = World::start().await;
    let agent = w.agent("executor").await;
    let mut mcp = w.mcp(&agent).await;
    for name in ["shepherd_accept_task", "shepherd_create_agent", "getTask"] {
        let frame = mcp
            .request("tools/call", json!({ "name": name, "arguments": {} }))
            .await;
        assert_eq!(frame["error"]["code"], -32602, "{frame}");
        assert!(frame.get("result").is_none());
    }
    assert_eq!(mcp.close().await.code, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn stdin_eof_drains_then_cancels_in_flight_calls() {
    let w = World::relayed().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    w.relay().set(Reply::Stall);
    mcp.start(
        "tools/call",
        json!({ "name": "shepherd_get_task",
                "arguments": { "project_id": seed.project, "task_id": task } }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    // rmcp gives in-flight handlers 5s to reply after EOF, then cancels them.
    let started = Instant::now();
    let exit = mcp.close().await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "exit waited {:?} on a call only the client's 30s timeout would end",
        started.elapsed()
    );
    assert_eq!(exit.code, 0, "{exit:?}");
    assert_eq!(exit.stdout, "", "no reply for a call cut short by EOF");
}

#[tokio::test(flavor = "multi_thread")]
async fn eight_calls_fill_the_slots_and_cancelling_them_sends_nothing() {
    let w = World::relayed().await;
    let agent = w.agent("executor").await;
    let (seed, task) = w.seed().await;
    let mut mcp = w.mcp(&agent).await;
    let get = json!({ "name": "shepherd_get_task",
                      "arguments": { "project_id": seed.project, "task_id": task } });

    w.relay().set(Reply::Stall);
    let mut stalled = Vec::new();
    for _ in 0..8 {
        stalled.push(mcp.start("tools/call", get.clone()).await);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    w.relay().set(Reply::Pass);
    let ninth = mcp.start("tools/call", get).await;
    let early = tokio::time::timeout(Duration::from_secs(1), mcp.recv()).await;
    assert!(early.is_err(), "a ninth call ran beside eight: {early:?}");

    for id in stalled {
        mcp.notify("notifications/cancelled", json!({ "requestId": id }))
            .await;
    }
    // Strict ordering: a frame for any cancelled id would arrive first and fail `response`.
    let frame = tokio::time::timeout(Duration::from_secs(10), mcp.response(ninth))
        .await
        .expect("cancelled calls release their slots");
    assert_eq!(frame["result"]["isError"], false, "{frame}");
    assert_eq!(mcp.close().await.code, 0);
}
