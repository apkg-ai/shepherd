// A08 and "ten concurrent agents preserve claim/review invariants", over the
// built daemon with one credential per agent.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::live::{Live, Reply, if_match};
use crate::work::{Agent, Board, agent_reviewed_board, agents, execute, finish, review};

fn items(value: Value) -> Vec<Value> {
    value["items"].as_array().unwrap().clone()
}

/// Every racer at once: each closure gets its agent index.
fn race<T: Send>(count: usize, attempt: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let barrier = Barrier::new(count);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..count)
            .map(|i| {
                let (barrier, attempt) = (&barrier, &attempt);
                scope.spawn(move || {
                    barrier.wait();
                    attempt(i)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

fn tally(replies: &[Reply]) -> BTreeMap<(u16, String), usize> {
    let mut counts = BTreeMap::new();
    for reply in replies {
        *counts
            .entry((reply.status, reply.code().to_string()))
            .or_default() += 1;
    }
    counts
}

#[test]
fn ten_agents_racing_for_one_task_and_then_its_review_win_once_each_time() {
    let live = Live::start();
    let c = &live.client;
    let board = agent_reviewed_board(&live, 1);
    let agents = agents(&live, 10);
    let task_path = format!("{}/tasks/{}", board.base, board.tasks[0]);
    let task = c.get(&live.owner, &task_path);

    let claims = race(10, |i| {
        let reply = c.post(
            &agents[i].token,
            &format!("{task_path}/claims"),
            &[if_match(&task)],
            &json!({ "phase": "execute" }),
        );
        (i, reply)
    });
    let winners: Vec<usize> = claims
        .iter()
        .filter(|(_, reply)| reply.status == 201)
        .map(|(i, _)| *i)
        .collect();
    let replies: Vec<Reply> = claims.into_iter().map(|(_, reply)| reply).collect();
    let expected = BTreeMap::from([
        ((201, String::new()), 1),
        ((412, "revision_conflict".to_string()), 9),
    ]);
    assert_eq!(tally(&replies), expected);
    let active = items(c.get(&live.owner, &format!("{}/claims?active=true", board.base)));
    assert_eq!(active.len(), 1, "one active claim: {active:?}");
    assert_eq!(active[0]["actor_id"], json!(agents[winners[0]].id));

    // The winner submits; the producer and nine others race for the review.
    let producer = &agents[winners[0]];
    let grant = &replies.iter().find(|r| r.status == 201).unwrap().body;
    finish(c, producer, &board.base, grant);
    let pending = items(c.get(
        &live.owner,
        &format!("{}/submissions?status=pending", board.base),
    ));
    let submission = &pending[0];
    let task = c.get(&live.owner, &task_path);
    let reviews = race(10, |i| {
        c.post(
            &agents[i].token,
            &format!("{task_path}/claims"),
            &[if_match(&task)],
            &json!({ "phase": "review", "submission_id": submission["id"] }),
        )
    });
    let expected = BTreeMap::from([
        ((201, String::new()), 1),
        ((403, "producer_cannot_review".to_string()), 1),
        // A review claim leaves the task revision alone, so losers see the live claim.
        ((409, "not_eligible".to_string()), 8),
    ]);
    assert_eq!(tally(&reviews), expected);
    let active = items(c.get(&live.owner, &format!("{}/claims?active=true", board.base)));
    assert_eq!(active.len(), 1, "one active review claim: {active:?}");
    assert_ne!(active[0]["actor_id"], json!(producer.id));
}

/// One agent's turn: review someone else's pending submission, else execute
/// open work. Returns the refusal when it lost a race.
fn turn(live: &Live, board: &Board, me: usize, agent: &Agent) -> Option<Result<(), Reply>> {
    let c = &live.client;
    let pending = items(c.get(
        &agent.token,
        &format!("{}/submissions?status=pending", board.base),
    ));
    let others: Vec<&Value> = pending
        .iter()
        .filter(|s| s["producer_id"] != json!(agent.id))
        .collect();
    if !others.is_empty() {
        return Some(review(c, agent, &board.base, others[me % others.len()]));
    }
    let work = items(c.get(&agent.token, &format!("{}/work?phase=execute", board.base)));
    if work.is_empty() {
        return None;
    }
    Some(execute(c, agent, &board.base, &work[me % work.len()]))
}

#[test]
fn ten_agents_working_thirty_tasks_finish_each_once_with_independent_reviews() {
    let live = Live::start();
    let c = &live.client;
    let board = agent_reviewed_board(&live, 30);
    let agents = agents(&live, 10);
    let done_path = format!("{}/tasks?status=done&limit=200", board.base);
    let finished = AtomicUsize::new(0);
    let refusals = Mutex::new(Vec::new());
    let deadline = Instant::now() + Duration::from_secs(120);

    race(10, |i| {
        while finished.load(Ordering::SeqCst) < 30 {
            assert!(Instant::now() < deadline, "agents did not finish in time");
            match turn(&live, &board, i, &agents[i]) {
                Some(Err(reply)) => refusals.lock().unwrap().push(reply),
                Some(Ok(())) => {}
                None => std::thread::sleep(Duration::from_millis(20)),
            }
            let done = items(c.get(&live.owner, &done_path)).len();
            finished.fetch_max(done, Ordering::SeqCst);
        }
    });

    // Losing a race is the only acceptable refusal.
    for reply in refusals.into_inner().unwrap() {
        assert!(
            matches!(
                (reply.status, reply.code()),
                (412, "revision_conflict") | (409, "not_eligible" | "terminal")
            ),
            "unexpected refusal {}: {}",
            reply.status,
            reply.body
        );
    }
    let active = items(c.get(&live.owner, &format!("{}/claims?active=true", board.base)));
    assert!(active.is_empty(), "no claim outlives the work: {active:?}");
    let epic = c.get(&live.owner, &format!("{}/epics/{}", board.base, board.epic));
    assert_eq!(epic["status"], "done", "{epic}");
    for task in &board.tasks {
        let task = c.get(&live.owner, &format!("{}/tasks/{task}", board.base));
        assert_eq!(
            (task["status"].as_str(), task["attempt_count"].as_i64()),
            (Some("done"), Some(1))
        );
        let id = task["id"].as_str().unwrap();
        let sessions = items(c.get(&live.owner, &format!("{}/tasks/{id}/sessions", board.base)));
        assert_eq!(
            sessions.len(),
            1,
            "one execute session for {id}: {sessions:?}"
        );
        let submissions = items(c.get(
            &live.owner,
            &format!("{}/submissions?task_id={id}", board.base),
        ));
        assert_eq!(submissions.len(), 1, "{submissions:?}");
        assert_eq!(submissions[0]["status"], "accepted");
        assert_eq!(submissions[0]["producer_id"], sessions[0]["actor_id"]);
        let reviews = items(c.get(
            &live.owner,
            &format!(
                "{}/submissions/{}/reviews",
                board.base,
                submissions[0]["id"].as_str().unwrap()
            ),
        ));
        assert_eq!(reviews.len(), 1, "{reviews:?}");
        assert_ne!(reviews[0]["actor_id"], submissions[0]["producer_id"]);
    }
}
