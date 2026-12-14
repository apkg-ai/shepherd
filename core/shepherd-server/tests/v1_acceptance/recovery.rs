// A11/A15/A19/A20 on the built daemon: a full restore keeps every credential
// and makes clients resync; a SIGKILL mid-report leaves each report whole or
// absent, and a same-key retry finishes it exactly once.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::daemon::run_cli;
use crate::live::{Live, exchange, if_match, lease, new_key};
use crate::work::{Agent, agent_reviewed_board, agents};

fn maintenance(live: &Live, args: &[&str]) {
    let output = run_cli(live.data.path(), live.home.path(), live.home.path(), args);
    assert!(
        output.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn high_water(live: &Live, base: &str) -> i64 {
    let history = live
        .client
        .get(&live.owner, &format!("{base}/history?limit=1"));
    history["items"][0]["id"].as_str().unwrap().parse().unwrap()
}

fn task_titles(live: &Live, base: &str) -> Vec<String> {
    let page = live
        .client
        .get(&live.owner, &format!("{base}/tasks?limit=200"));
    let mut titles: Vec<String> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["title"].as_str().unwrap().to_string())
        .collect();
    titles.sort();
    titles
}

/// The event stream's answer to `cursor`, read until the daemon closes it.
fn events_after(live: &Live, base: &str, cursor: i64) -> String {
    let head = format!(
        "GET {base}/events HTTP/1.1\r\nAuthorization: Bearer {}\r\nLast-Event-ID: {cursor}\r\n",
        live.owner
    );
    exchange(&live.client.addr, &head, "").unwrap()
}

#[test]
fn a_full_restore_keeps_credentials_and_streams_ask_clients_to_resync() {
    let mut live = Live::start();
    let board = agent_reviewed_board(&live, 2);
    let agent = &agents(&live, 1)[0];
    let at_backup = task_titles(&live, &board.base);
    live.stop();
    let backup = live.home.path().join("backup");
    maintenance(&live, &["backup", "--output", backup.to_str().unwrap()]);

    live.restart();
    let owner_before = live.owner.clone();
    for title in ["After backup 1", "After backup 2"] {
        live.client.created(
            &live.owner,
            &format!("{}/tasks", board.base),
            &json!({ "epic_id": board.epic, "title": title, "type_key": "code" }),
        );
    }
    let cursor = high_water(&live, &board.base);
    live.stop();
    maintenance(&live, &["restore", "--from", backup.to_str().unwrap()]);

    live.restart();
    assert_eq!(live.owner, owner_before, "restore keeps the owner token");
    let principal = live.client.get(&agent.token, "/api/v1/principal");
    assert_eq!(
        principal["id"],
        json!(agent.id),
        "restore keeps agent tokens"
    );
    assert_eq!(task_titles(&live, &board.base), at_backup);
    assert!(high_water(&live, &board.base) < cursor);

    let stream = events_after(&live, &board.base, cursor);
    assert!(stream.starts_with("HTTP/1.1 200"), "{stream}");
    let frame = stream
        .split("\n\n")
        .find(|frame| frame.contains("event: resync_required"))
        .unwrap_or_else(|| panic!("no resync frame: {stream}"));
    let data = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap();
    let data: Value = serde_json::from_str(data).unwrap();
    assert_eq!(data["reason"], "cursor_ahead", "{data}");
}

struct Pending {
    agent: usize,
    task: String,
    path: String,
    key: String,
    lease: (&'static str, String),
    body: Value,
}

/// Each agent holds an execute lease on its own task with a finding to cite.
fn prepared_reports(live: &Live, base: &str, tasks: &[String], agents: &[Agent]) -> Vec<Pending> {
    let c = &live.client;
    agents
        .iter()
        .zip(tasks)
        .enumerate()
        .map(|(i, (agent, task))| {
            let current = c.get(&live.owner, &format!("{base}/tasks/{task}"));
            let grant = c.post(
                &agent.token,
                &format!("{base}/tasks/{task}/claims"),
                &[if_match(&current)],
                &json!({ "phase": "execute" }),
            );
            assert_eq!(grant.status, 201, "{}", grant.body);
            let finding = c.created(
                &agent.token,
                &format!("{base}/documents"),
                &json!({
                    "owner_kind": "task",
                    "owner_id": task,
                    "kind": "finding",
                    "title": "Findings",
                    "body": "done",
                    "links": [],
                }),
            );
            Pending {
                agent: i,
                task: task.clone(),
                path: format!(
                    "{base}/claims/{}/report",
                    grant.body["claim"]["id"].as_str().unwrap()
                ),
                key: new_key(),
                lease: lease(&grant.body),
                body: json!({
                    "outcome": "succeeded",
                    "summary": "done",
                    "document_revision_ids": [finding["latest_revision_id"]],
                    "links": [],
                }),
            }
        })
        .collect()
}

/// Releases waiting workers when dropped.
struct Release<'a>(&'a AtomicBool);

impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn doctor_passes(data: &Path, home: &Path) {
    let output = run_cli(data, home, home, &["doctor", "--json"]);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    assert_eq!(
        (output.status.code(), report["status"].as_str()),
        (Some(0), Some("pass")),
        "{report}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_kill_during_reports_leaves_each_whole_or_absent_and_retries_apply_once() {
    let mut live = Live::start();
    let board = agent_reviewed_board(&live, 40);
    let agents = agents(&live, 10);
    let mut pending = Vec::new();
    for round in board.tasks.chunks(10) {
        pending.extend(prepared_reports(&live, &board.base, round, &agents));
    }

    // Every agent reports its four tasks while the daemon is killed mid-stream;
    // reports not yet sent at the fifth answer wait for the kill.
    let answered = AtomicUsize::new(0);
    let released = AtomicBool::new(false);
    let client = live.client.clone();
    let mut outcomes: Vec<Option<Value>> = Vec::new();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..agents.len())
            .map(|i| {
                let (client, agents, pending, answered, released) =
                    (&client, &agents, &pending, &answered, &released);
                scope.spawn(move || {
                    pending
                        .iter()
                        .filter(|p| p.agent == i)
                        .map(|p| {
                            while answered.load(Ordering::SeqCst) >= 5
                                && !released.load(Ordering::SeqCst)
                            {
                                std::thread::yield_now();
                            }
                            let reply = client.try_send(
                                &agents[i].token,
                                "POST",
                                &p.path,
                                &[("Idempotency-Key", p.key.clone()), p.lease.clone()],
                                Some(&p.body),
                            );
                            match reply {
                                Ok(reply) if reply.status == 201 => {
                                    answered.fetch_add(1, Ordering::SeqCst);
                                    Some(reply.body)
                                }
                                Ok(reply) => panic!("report refused: {}", reply.body),
                                Err(_) => None,
                            }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        // Opens the gate on a panic too, before the scope joins the workers.
        let gate = Release(&released);
        let deadline = Instant::now() + Duration::from_secs(30);
        while answered.load(Ordering::SeqCst) < 5 {
            assert!(Instant::now() < deadline, "no report was answered");
            std::thread::yield_now();
        }
        live.kill();
        drop(gate);
        let mut by_agent: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        for p in &pending {
            outcomes.push(by_agent[p.agent].remove(0));
        }
    });
    assert!(
        outcomes.iter().any(Option::is_none),
        "the kill interrupted some reports"
    );
    doctor_passes(live.data.path(), live.home.path());

    live.restart();
    let c = live.client.clone();
    for (p, outcome) in pending.iter().zip(&outcomes) {
        let task = c.get(&live.owner, &format!("{}/tasks/{}", board.base, p.task));
        let sessions = c.get(
            &live.owner,
            &format!("{}/tasks/{}/sessions", board.base, p.task),
        )["items"]
            .as_array()
            .unwrap()
            .clone();
        let claims = c.get(
            &live.owner,
            &format!("{}/claims?active=true&task_id={}", board.base, p.task),
        )["items"]
            .as_array()
            .unwrap()
            .len();
        // Whole or absent: the session, attempt count, phase and lease move together.
        match sessions.len() {
            1 => assert_eq!(
                (
                    task["attempt_count"].as_i64(),
                    task["phase"].as_str(),
                    claims
                ),
                (Some(1), Some("work_review"), 0)
            ),
            0 => {
                assert!(outcome.is_none(), "an answered report must be committed");
                assert_eq!(
                    (
                        task["attempt_count"].as_i64(),
                        task["phase"].as_str(),
                        claims
                    ),
                    (Some(0), Some("execution"), 1)
                );
            }
            n => panic!("{n} sessions for one report"),
        }

        let retried = c.send(
            &agents[p.agent].token,
            "POST",
            &p.path,
            &[("Idempotency-Key", p.key.clone()), p.lease.clone()],
            Some(&p.body),
        );
        assert_eq!(retried.status, 201, "same-key retry: {}", retried.body);
        if let Some(first) = outcome {
            assert_eq!(
                &retried.body, first,
                "a replay returns the original session"
            );
        }
        let sessions = c.get(
            &live.owner,
            &format!("{}/tasks/{}/sessions", board.base, p.task),
        );
        assert_eq!(
            sessions["items"].as_array().unwrap().len(),
            1,
            "applied once"
        );
    }
    live.stop();
    doctor_passes(live.data.path(), live.home.path());
}
