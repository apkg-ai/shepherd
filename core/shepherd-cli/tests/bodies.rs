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
