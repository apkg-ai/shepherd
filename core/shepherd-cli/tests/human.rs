//! Without `--json`: tables for pages, `key: value` lines for resources.

mod common;

use common::{World, id, key};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn pages_render_as_tables_with_the_next_cursor() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    for title in ["x".repeat(200), "third".into()] {
        w.cmd(&format!(
            "api createTask --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "epic_id": seed.epic, "title": title, "type_key": "code" })),
            key()
        ))
        .await
        .json();
    }

    let run = w
        .human(&format!("api listTasks --project-id {p} --limit 2"))
        .await;
    assert_eq!(run.code, 0, "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 4, "{run:?}");
    let header: Vec<&str> = lines[0].split_whitespace().collect();
    assert_eq!(header, ["id", "title", "status", "phase", "revision"]);
    assert!(lines[1].starts_with(&id(&seed.task)), "{run:?}");
    assert!(
        lines[2].contains(&format!("{}…", "x".repeat(60))),
        "{run:?}"
    );
    assert!(lines[3].starts_with("next cursor: "), "{run:?}");

    let run = w.human("api listAgents").await;
    assert_eq!(run.stdout, "(no items)\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn resources_render_as_dotted_lines_with_gate_reasons() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    let waiting = w
        .cmd(&format!(
            "api createTask --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "epic_id": seed.epic, "title": "Waits", "type_key": "code" })),
            key()
        ))
        .await
        .json();
    w.cmd(&format!(
        "api createDependency --project-id {p} --body-file {} --idempotency-key {}",
        w.body(&json!({
            "level": "task",
            "dependent_id": id(&waiting),
            "prerequisite_id": id(&seed.task),
        })),
        key()
    ))
    .await
    .json();

    let run = w
        .human(&format!(
            "api getTask --project-id {p} --task-id {}",
            id(&waiting)
        ))
        .await;
    assert_eq!(run.code, 0, "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(lines.contains(&"title: Waits"), "{run:?}");
    assert!(lines.contains(&"eligibility.can_execute: false"), "{run:?}");
    assert!(lines.contains(&"archives: -"), "{run:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("eligibility.reasons: - ")),
        "{run:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stored_control_characters_reach_the_terminal_escaped() {
    let w = World::start().await;
    let seed = w.seed().await;
    let p = &seed.project;
    let task = w
        .cmd(&format!(
            "api createTask --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "epic_id": seed.epic, "title": "a\u{1b}[2Jb", "type_key": "code" })),
            key()
        ))
        .await
        .json();
    assert_eq!(
        task["title"], "a\u{1b}[2Jb",
        "the daemon stores the title as given"
    );

    let shown = w
        .human(&format!(
            "api getTask --project-id {p} --task-id {}",
            id(&task)
        ))
        .await;
    let listed = w.human(&format!("api listTasks --project-id {p}")).await;
    for run in [&shown, &listed] {
        assert_eq!(run.code, 0, "{run:?}");
        assert!(!run.stdout.contains('\u{1b}'), "{run:?}");
        assert!(run.stdout.contains("a\\u{1b}[2Jb"), "{run:?}");
    }
}
