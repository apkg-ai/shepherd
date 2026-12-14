//! A18: each refusal of the shared negative table reaches a CLI user as the
//! daemon's own Problem on stderr, with the plan/09 exit code, and changes nothing.

mod common;

use common::{World, key};
use serde_json::{Value, json};
use shepherd_server::testing::parity::{Board, EXPIRED_LEASE, Row, expire_leases, same_problem};

fn exit_code(status: u16) -> i32 {
    match status {
        401 | 403 => 3,
        404 => 4,
        409 | 412 => 5,
        other => panic!("no table row answers {other}"),
    }
}

fn args(w: &World, row: &Row) -> Vec<String> {
    let mut args = vec!["api".to_string(), row.operation.to_string()];
    for (name, value) in &row.params {
        args.push(format!("--{}", name.replace('_', "-")));
        args.push(value.clone());
    }
    if let Some(body) = &row.body {
        args.extend(["--body-file".into(), w.body(body)]);
        args.extend(["--idempotency-key".into(), key()]);
    }
    if let Some(revision) = row.if_match {
        args.extend(["--if-match".into(), revision.to_string()]);
    }
    if row.operation == "claimTask" {
        args.extend(["--save-lease".into(), unsaved(w)]);
    }
    args
}

/// A lease path a refused claim must leave unwritten.
fn unsaved(w: &World) -> String {
    w.path("refused.lease").display().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_refusal_matches_rest_with_its_exit_code() {
    let w = World::start().await;
    let board = Board::seed(&w.server).await;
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
        let token = &board.agent(row.who).token_file;
        let args = args(&w, &row);
        let run = w.run_as(token, &args).await;
        let problem = run.problem(exit_code(row.status));
        same_problem(&problem, &rest.body);
        if let Some(at) = args.iter().position(|arg| arg == "--save-lease") {
            assert!(
                !std::path::Path::new(&args[at + 1]).exists(),
                "{}",
                row.name
            );
        }
        assert_eq!(board.state(&w.server).await, before, "{}", row.name);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_lease_is_refused_as_rest_refuses_it() {
    let w = World::start().await;
    let board = Board::seed(&w.server).await;
    let p = &board.project;
    let task = &board.lease_task;
    let current = board
        .get(&w.server, &format!("/api/v1/projects/{p}/tasks/{task}"))
        .await;
    let lease = board.path("claim.lease");
    let claim = vec![
        "task".to_string(),
        "claim".into(),
        "--project-id".into(),
        p.clone(),
        "--task-id".into(),
        task.clone(),
        "--phase".into(),
        "execute".into(),
        "--if-match".into(),
        current["revision"].to_string(),
        "--idempotency-key".into(),
        key(),
        "--save-lease".into(),
        lease.display().to_string(),
    ];
    w.run_as(&board.other.token_file, &claim).await.json();
    let held: Value = serde_json::from_str(&std::fs::read_to_string(&lease).unwrap()).unwrap();

    expire_leases(&w.server);
    let before = board.state(&w.server).await;
    let rest = board
        .renew(
            &w.server,
            held["claim_id"].as_str().unwrap(),
            held["lease_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(
        (rest.status, rest.body["code"].as_str()),
        (EXPIRED_LEASE.0, Some(EXPIRED_LEASE.1)),
        "{:?}",
        rest.body
    );
    let renew = [
        "claim",
        "renew",
        "--lease-file",
        &lease.display().to_string(),
        "--idempotency-key",
        &key(),
    ];
    let problem = w
        .run_as(&board.other.token_file, &renew)
        .await
        .problem(exit_code(EXPIRED_LEASE.0));
    same_problem(&problem, &rest.body);
    assert_eq!(board.state(&w.server).await, before);
    assert_eq!(json!(held["project_id"]), json!(p));
}
