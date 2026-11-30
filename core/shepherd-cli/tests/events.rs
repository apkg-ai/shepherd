//! `getEvents` writes one Event JSON per line and ends on resync or a closed reader.

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

#[tokio::test(flavor = "multi_thread")]
async fn streams_dropped_mid_body_resume_after_a_pause() {
    let w = World::start().await;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let arrivals = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&arrivals);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            seen.lock().unwrap().push(Instant::now());
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            // Closing short of the promised length is a transport error, not a clean end.
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: 1000\r\n\r\n: hi\n\n",
            );
        }
    });

    let p = key();
    let mut child = common::spawn(
        &url,
        w.owner_token(),
        &["api", "getEvents", "--project-id", &p],
    );
    let deadline = Instant::now() + WAIT;
    while arrivals.lock().unwrap().len() < 3 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let arrivals = arrivals.lock().unwrap().clone();

    assert!(arrivals.len() >= 3, "{} connections", arrivals.len());
    for pair in arrivals[..3].windows(2) {
        let gap = pair[1] - pair[0];
        assert!(gap >= Duration::from_millis(900), "resumed after {gap:?}");
    }
    assert!(
        child.try_wait().unwrap().is_none(),
        "the stream keeps resuming"
    );
}
