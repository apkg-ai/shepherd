//! `getEvents` writes one Event JSON per line and ends on resync or a closed reader.

mod common;

use std::time::Duration;

use common::{World, id, key};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::ChildStdout;

const WAIT: Duration = Duration::from_secs(10);

async fn next_event(lines: &mut Lines<BufReader<ChildStdout>>) -> Value {
    let line = tokio::time::timeout(WAIT, lines.next_line())
        .await
        .expect("an event in time")
        .unwrap()
        .expect("a line before the stream ended");
    serde_json::from_str(&line).unwrap_or_else(|err| panic!("{err}: {line}"))
}

async fn create_goal(w: &World, p: &str, title: &str) -> Value {
    w.cmd(&format!(
        "api createGoal --project-id {p} --body-file {} --idempotency-key {}",
        w.body(&json!({ "title": title })),
        key()
    ))
    .await
    .json()
}

#[tokio::test(flavor = "multi_thread")]
async fn events_replay_then_follow_as_one_json_object_per_line() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    let mut child = w.spawn_as(
        w.owner_token(),
        &["api", "getEvents", "--project-id", p, "--after", "0"],
    );
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();

    let mut previous = 0;
    loop {
        let event = next_event(&mut lines).await;
        assert_eq!(event["project_id"], p.as_str());
        let cursor: u64 = event["id"].as_str().unwrap().parse().unwrap();
        assert!(cursor > previous, "{event}");
        previous = cursor;
        if event["resource_id"] == seed.task["id"] {
            break;
        }
    }

    let goal = create_goal(&w, p, "Live").await;
    let event = next_event(&mut lines).await;
    assert_eq!(event["type"], "goal.changed");
    assert_eq!(event["resource_id"], id(&goal).as_str());
    child.kill().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn cursors_ahead_of_the_stream_exit_5_with_the_resync_cursor() {
    let w = World::start().await;
    let seed = w.seed().await;
    let run = w
        .cmd(&format!(
            "api getEvents --project-id {} --after 999999",
            seed.project
        ))
        .await;
    let failure = run.local(5);
    assert_eq!(failure["code"], "resync_required");
    assert_eq!(failure["reason"], "cursor_ahead");
    assert!(failure["cursor"].is_string(), "{failure}");
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_readers_end_the_stream_quietly() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    let mut child = w.spawn_as(
        w.owner_token(),
        &["api", "getEvents", "--project-id", p, "--after", "0"],
    );
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    next_event(&mut lines).await;
    drop(lines);

    let mut stderr = child.stderr.take().unwrap();
    for n in 0..3 {
        create_goal(&w, p, &format!("After close {n}")).await;
    }
    let status = tokio::time::timeout(WAIT, child.wait())
        .await
        .expect("the stream ends once its reader is gone")
        .unwrap();
    assert_eq!(status.code(), Some(0));
    let mut diagnostics = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut diagnostics)
        .await
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics}");
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_cursors_exit_2() {
    let w = World::start().await;
    let seed = w.seed().await;
    let problem = w
        .cmd(&format!(
            "api getEvents --project-id {} --after nope",
            seed.project
        ))
        .await
        .problem(2);
    assert_eq!(problem["code"], "invalid_cursor");
}

#[tokio::test(flavor = "multi_thread")]
async fn streams_refuse_output_files() {
    let w = World::start().await;
    let seed = w.seed().await;
    let out = w.path("events.ndjson");
    let failure = w
        .cmd(&format!(
            "api getEvents --project-id {} --output {}",
            seed.project,
            out.display()
        ))
        .await
        .local(2);
    assert!(
        failure["detail"].as_str().unwrap().contains("stdout"),
        "{failure}"
    );
    assert!(!out.exists());
}
