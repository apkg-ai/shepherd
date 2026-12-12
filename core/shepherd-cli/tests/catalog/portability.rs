use serde_json::Value;

use crate::common::{World, key};

/// The swept project exports to a file, and that file imports back as a new project.
pub async fn sweep(w: &World, project: &str) {
    let export = w.arg("export.json");
    let run = w
        .cmd(&format!(
            "api exportProject --project-id {project} --output {export}"
        ))
        .await;
    assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{run:#?}");
    let document: Value = serde_json::from_slice(&std::fs::read(&export).unwrap()).unwrap();
    assert_eq!(document["project"]["id"], project);

    let result = w
        .cmd(&format!(
            "api importProject --body-file {export} --idempotency-key {}",
            key()
        ))
        .await
        .json();
    assert_ne!(result["project_id"], project);
    let mapped = result["id_map"].as_array().unwrap();
    assert!(
        mapped.iter().any(|entry| entry["old_id"] == project),
        "{result}"
    );
}
