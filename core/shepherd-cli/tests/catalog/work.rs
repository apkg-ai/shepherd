use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::common::{World, id, key, rev};
use crate::hierarchy::{Seed, create_task, has};

/// Claims a task for one phase; returns the printed grant and its lease file.
async fn claim(w: &World, p: &str, task: &str, phase: &str) -> (Value, PathBuf) {
    let current = w
        .cmd(&format!("api getTask --project-id {p} --task-id {task}"))
        .await
        .json();
    let lease = w.path("claim.lease");
    let grant = w
        .cmd(&format!(
            "api claimTask --project-id {p} --task-id {task} --body-file {} --if-match {} --idempotency-key {} --save-lease {}",
            w.body(&json!({ "phase": phase })),
            rev(&current),
            key(),
            lease.display()
        ))
        .await
        .json();
    assert!(grant.get("lease_token").is_none(), "{grant}");
    (grant, lease)
}

/// A plan document with a second revision; returns that revision.
async fn draft_plan(w: &World, p: &str, task: &str) -> Value {
    let body = json!({
        "owner_kind": "task",
        "owner_id": task,
        "kind": "plan",
        "title": "Plan",
        "body": "step one",
        "links": [],
    });
    let document = w
        .cmd(&format!(
            "api createDocument --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&body),
            key()
        ))
        .await
        .json();
    w.cmd(&format!(
        "api createDocumentRevision --project-id {p} --document-id {} --body-file {} --if-match {} --idempotency-key {}",
        id(&document),
        w.body(&json!({ "body": "step one, revised", "links": [] })),
        rev(&document),
        key()
    ))
    .await
    .json()
}

/// Selects the plan revision and reports the plan claim, producing a plan submission.
async fn submit_plan(w: &World, p: &str, task: &str, claim: &Value, lease: &Path, plan: &Value) {
    let current = w
        .cmd(&format!("api getTask --project-id {p} --task-id {task}"))
        .await
        .json();
    let selected = w
        .cmd(&format!(
            "api selectTaskPlan --project-id {p} --task-id {task} --body-file {} --if-match {} --idempotency-key {}",
            w.body(&json!({ "document_revision_id": id(plan) })),
            rev(&current),
            key()
        ))
        .await
        .json();
    assert_eq!(selected["selected_plan_revision_ids"][0], id(plan));
    let report = json!({
        "outcome": "succeeded",
        "summary": "plan drafted",
        "document_revision_ids": [id(plan)],
        "links": [],
    });
    w.cmd(&format!(
        "api reportClaim --project-id {p} --claim-id {} --body-file {} --idempotency-key {} --lease-file {}",
        id(claim),
        w.body(&report),
        key(),
        lease.display()
    ))
    .await
    .json();
}

async fn pending_submission(w: &World, p: &str, task: &str) -> Value {
    let page = w
        .cmd(&format!(
            "api listSubmissions --project-id {p} --task-id {task} --status pending"
        ))
        .await
        .json();
    page["items"][0].clone()
}

/// Work discovery, documents, claims, reports, submissions, reviews, history and events.
pub async fn sweep(w: &World, seed: &Seed) {
    let (p, t) = (&seed.project, &seed.task);
    let work = w
        .cmd(&format!("api listWork --project-id {p} --phase plan"))
        .await
        .json();
    assert!(has(&work, t), "{work}");
    let context = w
        .cmd(&format!(
            "api getTaskContext --project-id {p} --task-id {t}"
        ))
        .await
        .json();
    assert_eq!(context["task"]["id"], t.as_str());

    let plan = draft_plan(w, p, t).await;
    let document = &plan["document_id"];
    let documents = w
        .cmd(&format!(
            "api listDocuments --project-id {p} --owner-kind task --owner-id {t} --kind plan"
        ))
        .await
        .json();
    assert_eq!(documents["items"].as_array().unwrap().len(), 1);
    let read = w
        .cmd(&format!(
            "api getDocument --project-id {p} --document-id {}",
            document.as_str().unwrap()
        ))
        .await
        .json();
    assert_eq!(&read["id"], document);
    let revisions = w
        .cmd(&format!(
            "api listDocumentRevisions --project-id {p} --document-id {}",
            document.as_str().unwrap()
        ))
        .await
        .json();
    assert!(has(&revisions, &id(&plan)));
    let read = w
        .cmd(&format!(
            "api getDocumentRevision --project-id {p} --revision-id {}",
            id(&plan)
        ))
        .await
        .json();
    assert_eq!(read["body"], "step one, revised");

    let (grant, lease) = claim(w, p, t, "plan").await;
    let claim = &grant["claim"];
    let active = w
        .cmd(&format!(
            "api listClaims --project-id {p} --task-id {t} --active true"
        ))
        .await
        .json();
    assert!(has(&active, &id(claim)));
    let renewed = w
        .cmd(&format!(
            "api renewClaim --project-id {p} --claim-id {} --body-file {} --idempotency-key {} --lease-file {}",
            id(claim),
            w.body(&json!({ "ttl_seconds": 600 })),
            key(),
            lease.display()
        ))
        .await
        .json();
    assert_eq!(renewed["id"], claim["id"]);
    submit_plan(w, p, t, claim, &lease, &plan).await;
    let sessions = w
        .cmd(&format!(
            "api listTaskSessions --project-id {p} --task-id {t}"
        ))
        .await
        .json();
    assert!(!sessions["items"].as_array().unwrap().is_empty());
    let learnings = w
        .cmd(&format!(
            "api listEpicLearnings --project-id {p} --epic-id {}",
            seed.epic
        ))
        .await
        .json();
    assert!(learnings["items"].as_array().is_some(), "{learnings}");

    reviews(w, p, t).await;
    withdrawal(w, seed).await;
    release(w, seed).await;

    let history = w
        .cmd(&format!(
            "api listHistory --project-id {p} --resource-id {t}"
        ))
        .await
        .json();
    assert!(!history["items"].as_array().unwrap().is_empty());
    first_event(w, p).await;
}

async fn reviews(w: &World, p: &str, t: &str) {
    let submission = pending_submission(w, p, t).await;
    let s = id(&submission);
    let read = w
        .cmd(&format!(
            "api getSubmission --project-id {p} --submission-id {s}"
        ))
        .await
        .json();
    assert_eq!(read["id"], s.as_str());
    let review = w
        .cmd(&format!(
            "api reviewSubmission --project-id {p} --submission-id {s} --body-file {} --if-match {} --idempotency-key {}",
            w.body(&json!({ "decision": "approve", "reason": "sound plan" })),
            rev(&submission),
            key()
        ))
        .await
        .json();
    assert_eq!(review["decision"], "approve");
    let reviews = w
        .cmd(&format!(
            "api listSubmissionReviews --project-id {p} --submission-id {s}"
        ))
        .await
        .json();
    assert!(has(&reviews, &id(&review)));
}

async fn withdrawal(w: &World, seed: &Seed) {
    let (p, t) = (&seed.project, &seed.second);
    let plan = draft_plan(w, p, t).await;
    let (grant, lease) = claim(w, p, t, "plan").await;
    submit_plan(w, p, t, &grant["claim"], &lease, &plan).await;
    let pending = pending_submission(w, p, t).await;
    let withdrawn = w
        .cmd(&format!(
            "api withdrawSubmission --project-id {p} --submission-id {} --body-file {} --if-match {} --idempotency-key {}",
            id(&pending),
            w.reason("superseded"),
            rev(&pending),
            key()
        ))
        .await
        .json();
    assert_eq!(withdrawn["status"], "withdrawn");
}

async fn release(w: &World, seed: &Seed) {
    let p = &seed.project;
    let fresh = create_task(w, w.owner_token(), p, &seed.epic, "T4").await;
    let (grant, lease) = claim(w, p, &id(&fresh), "plan").await;
    let released = w
        .cmd(&format!(
            "api releaseClaim --project-id {p} --claim-id {} --idempotency-key {} --lease-file {}",
            id(&grant["claim"]),
            key(),
            lease.display()
        ))
        .await
        .json();
    assert_eq!(released["status"], "released");
}

/// The stream replays from the start; its first line is one event.
async fn first_event(w: &World, p: &str) {
    let mut child = w.spawn_as(
        w.owner_token(),
        &["api", "getEvents", "--project-id", p, "--after", "0"],
    );
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let line = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
        .await
        .expect("an event within 10s")
        .unwrap()
        .expect("a line before the stream ended");
    let event: Value = serde_json::from_str(&line).unwrap();
    assert!(event["id"].is_string(), "{event}");
    child.kill().await.unwrap();
}
