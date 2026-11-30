//! Credentials and leases reach only new 0600 files, never stdout or stderr.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::{Run, World, assert_secret_free, bare, id, key, mode, rev};
use serde_json::{Value, json};

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

async fn agents(w: &World) -> usize {
    let page = w.cmd("api listAgents").await.json();
    page["items"].as_array().unwrap().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_tokens_go_only_to_a_new_0600_file_usable_as_token_file() {
    let w = World::start().await;
    let token = w.path("agent.token");
    let label = w.body(&json!({ "label": "worker" }));
    let run = w
        .cmd(&format!(
            "api createAgent --body-file {label} --output {}",
            token.display()
        ))
        .await;
    let printed = run.json();
    assert_eq!(printed.as_object().unwrap().len(), 1, "{printed}");
    assert_eq!(printed["actor"]["label"], "worker");

    assert_eq!(mode(&token), 0o600);
    let secret = std::fs::read_to_string(&token).unwrap();
    assert_eq!(secret.lines().count(), 1);
    assert_secret_free(&run, secret.trim_end());

    let me = w.cmd_as(&token, "api getPrincipal").await;
    assert_eq!(me.json()["id"], printed["actor"]["id"]);
    assert_secret_free(&me, secret.trim_end());

    let human_token = w.path("human.token");
    let owner = w.owner_token().to_str().unwrap();
    let human = bare(&[
        "--url",
        &w.server.base_url,
        "--token-file",
        owner,
        "--output",
        human_token.to_str().unwrap(),
        "api",
        "createAgent",
        "--body-file",
        &label,
    ])
    .await;
    assert_eq!(human.code, 0, "{human:?}");
    assert!(human.stdout.contains("actor.label: worker"), "{human:?}");
    assert_secret_free(
        &human,
        std::fs::read_to_string(&human_token).unwrap().trim_end(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn credential_commands_refuse_to_run_without_a_new_output_file() {
    let w = World::start().await;
    let label = w.body(&json!({ "label": "worker" }));

    let failure = w
        .cmd(&format!("api createAgent --body-file {label}"))
        .await
        .local(2);
    assert!(
        failure["detail"].as_str().unwrap().contains("--output"),
        "{failure}"
    );

    let existing = w.path("existing.token");
    std::fs::write(&existing, "keep me\n").unwrap();
    w.cmd(&format!(
        "api createAgent --body-file {label} --output {}",
        existing.display()
    ))
    .await
    .local(2);
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), "keep me\n");

    let login = w.body(&json!({ "owner_token": "unused" }));
    w.cmd(&format!("api createBrowserSession --body-file {login}"))
        .await
        .local(2);

    assert_eq!(agents(&w).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_session_csrf_tokens_go_only_to_the_output_file() {
    let w = World::start().await;
    let owner_token = std::fs::read_to_string(w.owner_token()).unwrap();
    let login = w.body(&json!({ "owner_token": owner_token.trim_end() }));
    let csrf = w.path("csrf");
    let run = w
        .cmd(&format!(
            "api createBrowserSession --body-file {login} --output {}",
            csrf.display()
        ))
        .await;
    let printed = run.json();
    assert!(printed.get("csrf_token").is_none(), "{printed}");
    assert!(printed["expires_at"].is_string(), "{printed}");
    assert_eq!(mode(&csrf), 0o600);
    assert_secret_free(&run, std::fs::read_to_string(&csrf).unwrap().trim_end());
    assert_secret_free(&run, owner_token.trim_end());
}

async fn claim(w: &World, p: &str, task: &Value, lease: &Path) -> Run {
    w.cmd(&format!(
        "api claimTask --project-id {p} --task-id {} --body-file {} --if-match {} --idempotency-key {} --save-lease {}",
        id(task),
        w.body(&json!({ "phase": "execute" })),
        rev(task),
        key(),
        lease.display()
    ))
    .await
}

async fn active_claims(w: &World, p: &str) -> Vec<Value> {
    let page = w
        .cmd(&format!("api listClaims --project-id {p} --active true"))
        .await
        .json();
    page["items"].as_array().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn claim_leases_go_only_to_a_new_0600_lease_file() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    let lease = w.path("claim.lease");
    let run = claim(&w, p, &seed.task, &lease).await;
    let grant = run.json();
    assert!(grant.get("lease_token").is_none(), "{grant}");
    assert_eq!(grant["claim"]["task_id"], seed.task["id"]);
    assert!(grant["context"]["task"].is_object(), "{grant}");

    assert_eq!(mode(&lease), 0o600);
    let record = read_json(&lease);
    assert_eq!(record["project_id"], p.as_str());
    assert_eq!(record["task_id"], seed.task["id"]);
    assert_eq!(record["claim_id"], grant["claim"]["id"]);
    assert_eq!(record["phase"], "execute");
    let secret = record["lease_token"].as_str().unwrap();
    assert_secret_free(&run, secret);

    let renewed = w
        .cmd(&format!(
            "api renewClaim --project-id {p} --claim-id {} --body-file {} --idempotency-key {} --lease-file {}",
            id(&grant["claim"]),
            w.body(&json!({ "ttl_seconds": 600 })),
            key(),
            lease.display()
        ))
        .await;
    assert_eq!(renewed.json()["id"], grant["claim"]["id"]);
    assert_secret_free(&renewed, secret);
}

#[tokio::test(flavor = "multi_thread")]
async fn claims_refuse_an_existing_lease_file_before_claiming() {
    let w = World::start().await;
    let seed = w.seed().await;
    let lease = w.path("claim.lease");
    std::fs::write(&lease, "keep me\n").unwrap();

    claim(&w, &seed.project, &seed.task, &lease).await.local(2);
    assert_eq!(std::fs::read_to_string(&lease).unwrap(), "keep me\n");
    assert!(active_claims(&w, &seed.project).await.is_empty());
    let task = w
        .cmd(&format!(
            "api getTask --project-id {} --task-id {}",
            seed.project,
            id(&seed.task)
        ))
        .await
        .json();
    assert_eq!(rev(&task), rev(&seed.task));
}

#[tokio::test(flavor = "multi_thread")]
async fn rejected_claims_leave_no_lease_file() {
    let w = World::start().await;
    let seed = w.seed().await;
    let lease = w.path("claim.lease");
    let mut stale = seed.task.clone();
    stale["revision"] = json!(99);

    claim(&w, &seed.project, &stale, &lease).await.problem(5);
    assert!(!lease.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_lease_files_are_refused_before_sending() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    let lease = w.path("claim.lease");
    let grant = claim(&w, p, &seed.task, &lease).await.json();
    let before = active_claims(&w, p).await;
    std::fs::set_permissions(&lease, PermissionsExt::from_mode(0o644)).unwrap();

    let failure = w
        .cmd(&format!(
            "api releaseClaim --project-id {p} --claim-id {} --idempotency-key {} --lease-file {}",
            id(&grant["claim"]),
            key(),
            lease.display()
        ))
        .await
        .local(2);
    assert!(
        failure["detail"].as_str().unwrap().contains("0600"),
        "{failure}"
    );
    assert_eq!(active_claims(&w, p).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn output_writes_results_to_a_new_file_and_refuses_existing_ones() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;

    let out = w.path("project.json");
    let run = w
        .cmd(&format!(
            "api getProject --project-id {p} --output {}",
            out.display()
        ))
        .await;
    assert_eq!(run.code, 0, "{run:?}");
    assert!(run.stdout.is_empty() && run.stderr.is_empty(), "{run:?}");
    let project = w
        .cmd(&format!("api getProject --project-id {p}"))
        .await
        .json();
    assert_eq!(read_json(&out), project);

    let body = w.body(&json!({ "name": "Q" }));
    w.cmd(&format!(
        "api createProject --body-file {body} --idempotency-key {} --output {}",
        key(),
        out.display()
    ))
    .await
    .local(2);
    let projects = w.cmd("api listProjects").await.json();
    assert_eq!(projects["items"].as_array().unwrap().len(), 1);
}
