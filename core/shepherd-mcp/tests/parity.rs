//! A18: each refusal of the shared negative table reaches an MCP client as an
//! `isError` result carrying the daemon's own Problem, and changes nothing.

mod common;

use common::{Mcp, World, adapter_map, key};
use serde_json::{Value, json};
use shepherd_server::testing::parity::{
    Board, EXPIRED_LEASE, Row, Who, expire_leases, request, same_problem,
};

fn tool(operation: &str) -> String {
    adapter_map()
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["operation_id"] == operation)
        .and_then(|entry| entry["mcp"].as_str())
        .unwrap_or_else(|| panic!("{operation} has no MCP tool"))
        .to_string()
}

/// Path parameters and body fields side by side, as the tools take them.
fn arguments(row: &Row) -> Value {
    let mut arguments = json!({});
    for (name, value) in &row.params {
        arguments[*name] = json!(value);
    }
    for (name, value) in row.body.iter().flat_map(|body| body.as_object().unwrap()) {
        arguments[name] = value.clone();
    }
    if row.body.is_some() {
        arguments["idempotency_key"] = json!(key());
    }
    if let Some(revision) = row.if_match {
        arguments["expected_revision"] = json!(revision);
    }
    arguments
}

#[tokio::test(flavor = "multi_thread")]
async fn every_refusal_matches_rest() {
    let w = World::start().await;
    let board = Board::seed(&w.server).await;
    let mut servers = Vec::new();
    // Revocation follows startup, which refuses a revoked token outright.
    for who in [Who::Producer, Who::Other, Who::Revoked] {
        let (mcp, _) = Mcp::legacy(w.url(), &board.agent(who).token_file).await;
        servers.push(mcp);
    }
    board.revoke(&w.server).await;

    for row in board.rows(&w.server).await {
        let before = board.state(&w.server).await;
        let rest = board.answer(&w.server, &row).await;
        assert_eq!(
            (rest.status, rest.body["code"].as_str()),
            (row.status, Some(row.code)),
            "{}: {:?}",
            row.name,
            rest.body
        );
        let mcp = &mut servers[row.who as usize];
        let problem = mcp.call(&tool(row.operation), arguments(&row)).await.err();
        same_problem(&problem, &rest.body);
        assert_eq!(board.state(&w.server).await, before, "{}", row.name);
    }
    for mcp in servers {
        mcp.finish().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_lease_is_refused_as_rest_refuses_it() {
    let w = World::start().await;
    let board = Board::seed(&w.server).await;
    let p = &board.project;
    let task = &board.lease_task;
    let mut mcp = Mcp::legacy(w.url(), &board.other.token_file).await.0;
    let mut claim = mcp
        .claim_args(
            p.parse().unwrap(),
            task.parse().unwrap(),
            "execute",
            json!({}),
        )
        .await;
    let grant = mcp.call("shepherd_claim_task", claim.clone()).await.ok();
    let claim_id = grant["claim"]["id"].as_str().unwrap().to_string();

    // The server keeps the lease from MCP clients; a same-key replay hands it to REST.
    let headers = [
        (
            "Idempotency-Key",
            claim["idempotency_key"].as_str().unwrap().to_string(),
        ),
        ("If-Match", format!("\"{}\"", claim["expected_revision"])),
    ];
    let path = format!("/api/v1/projects/{p}/tasks/{task}/claims");
    let body = json!({ "phase": "execute" });
    let replay = request(
        &w.server,
        &board.other.token,
        "POST",
        &path,
        &headers,
        Some(&body),
    )
    .await;
    assert_eq!(
        replay.body["claim"]["id"],
        json!(claim_id),
        "{:?}",
        replay.body
    );
    let lease = replay.body["lease_token"].as_str().unwrap().to_string();

    expire_leases(&w.server);
    let before = board.state(&w.server).await;
    let rest = board.renew(&w.server, &claim_id, &lease).await;
    assert_eq!(
        (rest.status, rest.body["code"].as_str()),
        (EXPIRED_LEASE.0, Some(EXPIRED_LEASE.1)),
        "{:?}",
        rest.body
    );
    claim = json!({ "project_id": p, "claim_id": claim_id, "idempotency_key": key() });
    let problem = mcp.call("shepherd_renew_claim", claim).await.err();
    same_problem(&problem, &rest.body);
    assert_eq!(board.state(&w.server).await, before);
    mcp.finish().await;
}
