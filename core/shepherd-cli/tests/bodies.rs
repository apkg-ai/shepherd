//! Request bodies come from a file or stdin and reach the daemon as typed JSON.

mod common;

use common::{World, key};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn bodies_read_from_stdin_with_a_dash() {
    let w = World::start().await;
    let line = format!(
        "api createProject --body-file - --idempotency-key {}",
        key()
    );
    let project = w
        .cmd_stdin(&line, &json!({ "name": "From stdin" }).to_string())
        .await
        .json();
    assert_eq!(project["name"], "From stdin");

    let failure = w.cmd_stdin(&line, "not json").await.local(2);
    assert!(
        failure["detail"].as_str().unwrap().starts_with("body -:"),
        "{failure}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn bodies_with_fields_outside_the_contract_are_refused_before_sending() {
    let w = World::start().await;
    let typo = w.body(&json!({ "name": "P", "descripton": "typo" }));
    let failure = w
        .cmd(&format!(
            "api createProject --body-file {typo} --idempotency-key {}",
            key()
        ))
        .await
        .local(2);
    assert!(
        failure["detail"].as_str().unwrap().contains("`descripton`"),
        "{failure}"
    );

    let settings = json!({
        "proposal_gate": true,
        "planning_required": false,
        "plan_review": "human",
        "work_review": "human",
        "memory": true,
        "review_quorum": 2,
    });
    let nested = w.body(&json!({ "name": "P", "settings": settings }));
    let failure = w
        .cmd(&format!(
            "api createProject --body-file {nested} --idempotency-key {}",
            key()
        ))
        .await
        .local(2);
    assert!(
        failure["detail"]
            .as_str()
            .unwrap()
            .contains("`settings.review_quorum`"),
        "{failure}"
    );

    let projects = w.cmd("api listProjects").await.json();
    assert!(projects["items"].as_array().unwrap().is_empty());
}
