//! A reply or secret that cannot be written after the daemon applied the command exits 6 and says so.

mod common;

use common::{World, id, key, rev};
use serde_json::{Value, json};

#[track_caller]
fn unsaved(failure: &Value) -> &str {
    assert_eq!(failure["code"], "client_output", "{failure}");
    assert_eq!(failure["unknown_outcome"], false, "{failure}");
    failure["detail"].as_str().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_leases_name_the_granted_claim() {
    let w = World::start().await;
    let seed = w.seed().await;
    let lease = w.path("lease");
    let run = w
        .capped(
            &[
                "api",
                "claimTask",
                "--project-id",
                &seed.project,
                "--task-id",
                &id(&seed.task),
                "--body-file",
                &w.body(&json!({ "phase": "execute" })),
                "--if-match",
                &rev(&seed.task),
                "--idempotency-key",
                &key(),
                "--save-lease",
                lease.to_str().unwrap(),
            ],
            None,
        )
        .await;

    let failure = run.local(6);
    let detail = unsaved(&failure);
    assert!(!lease.exists(), "an incomplete lease is removed");
    let claims = w
        .cmd(&format!("api listClaims --project-id {}", seed.project))
        .await
        .json();
    let claim = &claims["items"][0];
    assert_eq!(claim["status"], "active", "{claims}");
    assert!(
        detail.starts_with(&format!("claim {} was granted", id(claim))),
        "{detail}"
    );
    assert!(detail.contains("the file was removed"), "{detail}");
    assert!(
        detail.contains(&format!(
            "it lapses at {}",
            claim["expires_at"].as_str().unwrap()
        )),
        "{detail}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_agent_tokens_name_the_agent_to_revoke() {
    let w = World::start().await;
    let token = w.path("agent.token");
    let run = w
        .capped(
            &[
                "api",
                "createAgent",
                "--body-file",
                &w.body(&json!({ "label": "lost" })),
                "--output",
                token.to_str().unwrap(),
            ],
            None,
        )
        .await;

    let failure = run.local(6);
    let detail = unsaved(&failure);
    assert!(!token.exists());
    let agents = w.cmd("api listAgents").await.json();
    let agent = &agents["items"][0];
    assert_eq!(agent["label"], "lost", "{agents}");
    assert!(
        detail.starts_with(&format!("agent {} was created", id(agent))),
        "{detail}"
    );
    assert!(
        detail.contains(&format!("revokeAgent --agent-id {}", id(agent))),
        "{detail}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_that_cannot_be_written_say_the_command_ran() {
    let w = World::start().await;
    let seed = w.seed().await;
    let create = |title: &str| {
        vec![
            "api".to_string(),
            "createGoal".to_string(),
            "--project-id".to_string(),
            seed.project.clone(),
            "--body-file".to_string(),
            w.body(&json!({ "title": title })),
            "--idempotency-key".to_string(),
            key(),
        ]
    };

    let output = w.path("goal.json");
    let mut to_file = create("to output");
    to_file.extend(["--output".to_string(), output.to_str().unwrap().to_string()]);
    let failure = w.capped(&to_file, None).await.local(6);
    let detail = unsaved(&failure);
    assert!(detail.contains("--output failed"), "{detail}");
    assert!(detail.contains("Read the resource again"), "{detail}");
    assert!(!output.exists());

    let stdout = w.path("stdout");
    let failure = w.capped(&create("to stdout"), Some(&stdout)).await.local(6);
    let detail = unsaved(&failure);
    assert!(detail.contains("stdout failed"), "{detail}");

    let goals = w
        .cmd(&format!("api listGoals --project-id {}", seed.project))
        .await
        .json();
    let titles: Vec<&str> = goals["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|goal| goal["title"].as_str().unwrap())
        .collect();
    assert!(titles.contains(&"to output"), "{goals}");
    assert!(titles.contains(&"to stdout"), "{goals}");
}
