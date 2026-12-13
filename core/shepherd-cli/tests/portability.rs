//! exportProject and importProject stream to a new file or stdout, and refuse before the request when they cannot.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::{World, key, run};
use serde_json::{Value, json};

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

async fn project_count(w: &World) -> usize {
    let page = w.cmd("api listProjects --limit 100").await.json();
    page["items"].as_array().unwrap().len()
}

async fn export_file(w: &World, project: &str) -> String {
    let export = w.arg("export.json");
    let run = w
        .cmd(&format!(
            "api exportProject --project-id {project} --output {export}"
        ))
        .await;
    assert_eq!(run.code, 0, "{run:#?}");
    export
}

#[track_caller]
fn unsaved(failure: &Value) -> &str {
    assert_eq!(failure["code"], "client_output", "{failure}");
    failure["detail"].as_str().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn json_mode_streams_results_to_stdout_unless_output_takes_them() {
    let w = World::start().await;
    let seed = w.seed().await;

    let run = w
        .cmd(&format!("api exportProject --project-id {}", seed.project))
        .await;
    assert!(run.stdout.ends_with("}\n"), "{run:#?}");
    let export = run.json();
    assert_eq!(export["version"], "2.0.0");
    assert_eq!(export["project"]["id"], seed.project);

    let result = w
        .cmd(&format!(
            "api importProject --body-file {} --idempotency-key {}",
            w.body(&export),
            key()
        ))
        .await
        .json();
    assert_ne!(result["project_id"], seed.project);
    let mapped = result["id_map"].as_array().unwrap();
    assert!(
        mapped.iter().any(|entry| entry["old_id"] == seed.project),
        "{result}"
    );

    let file = w.path("result.json");
    let run = w
        .cmd(&format!(
            "api importProject --body-file {} --idempotency-key {} --output {}",
            w.body(&export),
            key(),
            file.display()
        ))
        .await;
    assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{run:#?}");
    assert!(read_json(&file)["project_id"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn human_mode_writes_new_files_and_prints_the_imported_project() {
    let w = World::start().await;
    let seed = w.seed().await;

    let export = w.arg("export.json");
    let run = w
        .human(&format!(
            "api exportProject --project-id {} --output {export}",
            seed.project
        ))
        .await;
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "", "")
    );
    assert_eq!(read_json(Path::new(&export))["project"]["id"], seed.project);

    let result = w.path("result.json");
    let run = w
        .human(&format!(
            "api importProject --body-file {export} --idempotency-key {} --output {}",
            key(),
            result.display()
        ))
        .await;
    assert_eq!(run.code, 0, "{run:#?}");
    let imported = read_json(&result);
    let project = imported["project_id"].as_str().unwrap();
    assert_eq!(run.stdout, format!("project_id: {project}\n"));
    for file in [Path::new(&export), &result] {
        let mode = std::fs::metadata(file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{}", file.display());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_without_a_destination_is_refused_before_the_request() {
    let w = World::start().await;
    let seed = w.seed().await;
    let export = export_file(&w, &seed.project).await;
    let before = project_count(&w).await;

    for line in [
        format!("api exportProject --project-id {}", seed.project),
        format!(
            "api importProject --body-file {export} --idempotency-key {}",
            key()
        ),
    ] {
        let run = w.human(&line).await;
        assert_eq!(run.code, 2, "{run:#?}");
        assert!(
            run.stderr.contains("--output PATH, or pass --json"),
            "{run:#?}"
        );
    }

    let stdin = w
        .cmd(&format!(
            "api importProject --body-file - --idempotency-key {}",
            key()
        ))
        .await;
    assert!(stdin.local(2)["detail"].as_str().unwrap().contains("not -"));

    let taken = w
        .cmd(&format!(
            "api importProject --body-file {export} --idempotency-key {} --output {export}",
            key()
        ))
        .await;
    taken.local(2);
    assert!(Path::new(&export).exists());
    assert_eq!(project_count(&w).await, before, "no import ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unwritable_result_is_removed_and_the_same_key_recovers_an_import() {
    let w = World::start().await;
    let seed = w.seed().await;

    let lost = w.path("export.json");
    let run = w
        .capped(
            &[
                "api",
                "exportProject",
                "--project-id",
                &seed.project,
                "--output",
                lost.to_str().unwrap(),
            ],
            None,
        )
        .await;
    let detail = unsaved(&run.local(6)).to_string();
    assert!(detail.contains("Export the project again."), "{detail}");
    assert!(!lost.exists());

    let stdout = w.path("stdout.json");
    let run = w
        .capped(
            &["api", "exportProject", "--project-id", &seed.project],
            Some(&stdout),
        )
        .await;
    assert!(unsaved(&run.local(6)).contains("stdout failed"), "{run:#?}");

    let export = export_file(&w, &seed.project).await;
    let before = project_count(&w).await;
    let key = key();
    let result = w.path("result.json");
    let run = w
        .capped(
            &[
                "api",
                "importProject",
                "--body-file",
                &export,
                "--idempotency-key",
                &key,
                "--output",
                result.to_str().unwrap(),
            ],
            None,
        )
        .await;
    let detail = unsaved(&run.local(6)).to_string();
    assert!(detail.contains("same --idempotency-key"), "{detail}");
    assert!(!result.exists());

    let replay = w
        .cmd(&format!(
            "api importProject --body-file {export} --idempotency-key {key}"
        ))
        .await
        .json();
    assert!(replay["project_id"].is_string(), "{replay}");
    assert_eq!(project_count(&w).await, before + 1, "the retry replayed");
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_cannot_move_projects_and_imports_need_a_key() {
    let w = World::start().await;
    let seed = w.seed().await;
    let export = export_file(&w, &seed.project).await;

    let token = w.path("agent.token");
    let issued = w
        .cmd(&format!(
            "api createAgent --body-file {} --output {}",
            w.body(&json!({ "label": "mover" })),
            token.display()
        ))
        .await;
    assert_eq!(issued.code, 0, "{issued:#?}");
    for line in [
        format!("api exportProject --project-id {}", seed.project),
        format!(
            "api importProject --body-file {export} --idempotency-key {}",
            key()
        ),
    ] {
        let run = w.cmd_as(&token, &line).await;
        assert_eq!(run.problem(3)["code"], "forbidden", "{line}");
    }

    let unkeyed = w
        .cmd(&format!("api importProject --body-file {export}"))
        .await;
    assert_eq!(unkeyed.problem(2)["code"], "precondition_required");
}

#[tokio::test(flavor = "multi_thread")]
async fn exports_salvage_a_project_from_a_diagnostic_daemon() {
    let w = World::start().await;
    let seed = w.seed().await;
    let url = w.server.serve_diagnostic("dangling reference").await;

    let export = w.path("salvaged.json");
    let export_arg = export.to_str().unwrap();
    let exported = run(
        &url,
        w.owner_token(),
        &[
            "api",
            "exportProject",
            "--project-id",
            &seed.project,
            "--output",
            export_arg,
        ],
    )
    .await;
    assert_eq!(exported.code, 0, "{exported:#?}");
    let salvaged = read_json(&export);
    assert_eq!(salvaged["version"], "2.0.0");
    assert_eq!(salvaged["project"]["id"], seed.project);

    let body = w.body(&json!({ "name": "New" }));
    let refused = run(
        &url,
        w.owner_token(),
        &[
            "api",
            "createProject",
            "--body-file",
            &body,
            "--idempotency-key",
            &key(),
        ],
    )
    .await;
    let problem = refused.problem(7);
    assert_eq!(problem["code"], "integrity_failure", "{problem}");
}
