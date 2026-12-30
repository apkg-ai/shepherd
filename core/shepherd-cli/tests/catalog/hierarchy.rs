use std::path::Path;

use serde_json::{Value, json};

use crate::common::{World, id, key, rev};

/// A planning project with one open epic holding two claimable tasks.
pub struct Seed {
    pub project: String,
    pub epic: String,
    pub task: String,
    pub second: String,
}

pub fn has(page: &Value, id: &str) -> bool {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == id)
}

/// Projects, goals, epics, task types, tasks and dependencies through every command.
pub async fn sweep(w: &World, agent: &Path) -> Seed {
    let settings = json!({
        "proposal_gate": true,
        "planning_required": true,
        "plan_review": "human",
        "work_review": "human",
        "memory": false,
    });
    let body = w.body(&json!({ "name": "Sweep", "settings": settings }));
    let project = w
        .cmd(&format!(
            "api createProject --body-file {body} --idempotency-key {}",
            key()
        ))
        .await
        .json();
    let p = id(&project);
    assert!(has(&w.cmd("api listProjects").await.json(), &p));
    let read = w.cmd(&format!("api getProject --project-id {p}")).await;
    assert_eq!(read.json()["name"], "Sweep");
    let body = w.body(&json!({ "description": "swept" }));
    let updated = w
        .cmd(&format!(
            "api updateProject --project-id {p} --body-file {body} --if-match {} --idempotency-key {}",
            rev(&project),
            key()
        ))
        .await
        .json();
    assert_eq!(updated["description"], "swept");

    let goal = goals(w, &p).await;
    let epic = epics(w, &p, &goal, agent).await;
    task_types(w, &p).await;
    let (task, second) = tasks(w, &p, &epic, agent).await;

    let graph = w
        .cmd(&format!(
            "api getGoalGraph --project-id {p} --goal-id {goal}"
        ))
        .await
        .json();
    assert!(!graph["nodes"].as_array().unwrap().is_empty());

    let body = w.body(&json!({ "name": "Scratch" }));
    let scratch = w
        .cmd(&format!(
            "api createProject --body-file {body} --idempotency-key {}",
            key()
        ))
        .await
        .json();
    let archived = w
        .cmd(&format!(
            "api archiveProject --project-id {} --body-file {} --if-match {} --idempotency-key {}",
            id(&scratch),
            w.reason("cleanup"),
            rev(&scratch),
            key()
        ))
        .await
        .json();
    assert_eq!(archived["archived"], true);

    Seed {
        project: p,
        epic,
        task,
        second,
    }
}

async fn goals(w: &World, p: &str) -> String {
    let create = |title: &str| {
        format!(
            "api createGoal --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "title": title })),
            key()
        )
    };
    let goal = w.cmd(&create("G")).await.json();
    let g = id(&goal);
    let listed = w
        .cmd(&format!("api listGoals --project-id {p}"))
        .await
        .json();
    assert!(has(&listed, &g));
    w.cmd(&format!(
        "api updateGoal --project-id {p} --goal-id {g} --body-file {} --if-match {} --idempotency-key {}",
        w.body(&json!({ "description": "described" })),
        rev(&goal),
        key()
    ))
    .await
    .json();
    let read = w
        .cmd(&format!("api getGoal --project-id {p} --goal-id {g}"))
        .await
        .json();
    assert_eq!(read["description"], "described");

    let scratch = w.cmd(&create("G2")).await.json();
    let archived = w
        .cmd(&format!(
            "api archiveGoal --project-id {p} --goal-id {} --body-file {} --if-match {} --idempotency-key {}",
            id(&scratch),
            w.reason("cleanup"),
            rev(&scratch),
            key()
        ))
        .await
        .json();
    assert_eq!(archived["archived"], true);
    g
}

async fn create_epic(w: &World, token: &Path, p: &str, goal: &str, title: &str) -> Value {
    let body = w.body(&json!({ "goal_id": goal, "title": title }));
    w.cmd_as(
        token,
        &format!(
            "api createEpic --project-id {p} --body-file {body} --idempotency-key {}",
            key()
        ),
    )
    .await
    .json()
}

/// `api OP --project-id P --epic-id E --if-match REV --idempotency-key K [--body-file reason]`.
async fn epic_step(w: &World, op: &str, p: &str, epic: &Value, reason: Option<&str>) -> Value {
    let body = reason
        .map(|text| format!(" --body-file {}", w.reason(text)))
        .unwrap_or_default();
    w.cmd(&format!(
        "api {op} --project-id {p} --epic-id {} --if-match {} --idempotency-key {}{body}",
        id(epic),
        rev(epic),
        key()
    ))
    .await
    .json()
}

async fn epics(w: &World, p: &str, goal: &str, agent: &Path) -> String {
    let owner = w.owner_token();
    let epic = create_epic(w, owner, p, goal, "E1").await;
    let e = id(&epic);
    let listed = w
        .cmd(&format!(
            "api listEpics --project-id {p} --goal-id {goal} --status open"
        ))
        .await
        .json();
    assert!(has(&listed, &e));
    let epic = w
        .cmd(&format!(
            "api updateEpic --project-id {p} --epic-id {e} --body-file {} --if-match {} --idempotency-key {}",
            w.body(&json!({ "title": "E1b" })),
            rev(&epic),
            key()
        ))
        .await
        .json();
    let read = w
        .cmd(&format!("api getEpic --project-id {p} --epic-id {e}"))
        .await
        .json();
    assert_eq!(read["title"], "E1b");
    w.cmd(&format!("api getEpicGraph --project-id {p} --epic-id {e}"))
        .await
        .json();
    let blocked = epic_step(w, "blockEpic", p, &epic, Some("waiting")).await;
    assert!(!blocked["blocks"].as_array().unwrap().is_empty());
    let unblocked = epic_step(w, "unblockEpic", p, &blocked, None).await;
    assert!(unblocked["blocks"].as_array().unwrap().is_empty());

    let proposed = create_epic(w, agent, p, goal, "E2").await;
    assert_eq!(proposed["status"], "proposed");
    let accepted = epic_step(w, "acceptEpic", p, &proposed, None).await;
    assert_eq!(accepted["status"], "open");

    let empty = create_epic(w, owner, p, goal, "E3").await;
    let completed = epic_step(w, "completeEpic", p, &empty, Some("nothing to do")).await;
    assert_eq!(completed["status"], "done");

    let scratch = create_epic(w, owner, p, goal, "E4").await;
    let cancelled = epic_step(w, "cancelEpic", p, &scratch, Some("descoped")).await;
    assert_eq!(cancelled["status"], "cancelled");
    let archived = epic_step(w, "archiveEpic", p, &cancelled, Some("cleanup")).await;
    assert_eq!(archived["archived"], true);
    e
}

async fn task_types(w: &World, p: &str) {
    let created = w
        .cmd(&format!(
            "api createTaskType --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "key": "docs", "label": "Docs" })),
            key()
        ))
        .await
        .json();
    let relabeled = w
        .cmd(&format!(
            "api updateTaskType --project-id {p} --type-id {} --body-file {} --if-match {} --idempotency-key {}",
            id(&created),
            w.body(&json!({ "label": "Documentation" })),
            rev(&created),
            key()
        ))
        .await
        .json();
    assert_eq!(relabeled["label"], "Documentation");
    let listed = w
        .cmd(&format!("api listTaskTypes --project-id {p}"))
        .await
        .json();
    assert!(has(&listed, &id(&created)));
}

pub async fn create_task(w: &World, token: &Path, p: &str, epic: &str, title: &str) -> Value {
    let body = w.body(&json!({ "epic_id": epic, "title": title, "type_key": "code" }));
    w.cmd_as(
        token,
        &format!(
            "api createTask --project-id {p} --body-file {body} --idempotency-key {}",
            key()
        ),
    )
    .await
    .json()
}

/// `api OP --project-id P --task-id T --if-match REV --idempotency-key K [--body-file reason]`.
async fn task_step(w: &World, op: &str, p: &str, task: &Value, reason: Option<&str>) -> Value {
    let body = reason
        .map(|text| format!(" --body-file {}", w.reason(text)))
        .unwrap_or_default();
    w.cmd(&format!(
        "api {op} --project-id {p} --task-id {} --if-match {} --idempotency-key {}{body}",
        id(task),
        rev(task),
        key()
    ))
    .await
    .json()
}

async fn tasks(w: &World, p: &str, epic: &str, agent: &Path) -> (String, String) {
    let owner = w.owner_token();
    let task = create_task(w, owner, p, epic, "T1").await;
    let t = id(&task);
    let listed = w
        .cmd(&format!(
            "api listTasks --project-id {p} --epic-id {epic} --phase planning"
        ))
        .await
        .json();
    assert!(has(&listed, &t));
    w.cmd(&format!(
        "api updateTask --project-id {p} --task-id {t} --body-file {} --if-match {} --idempotency-key {}",
        w.body(&json!({ "description": "first" })),
        rev(&task),
        key()
    ))
    .await
    .json();
    let read = w
        .cmd(&format!("api getTask --project-id {p} --task-id {t}"))
        .await
        .json();
    assert_eq!(read["description"], "first");

    let proposed = create_task(w, agent, p, epic, "T2").await;
    assert_eq!(proposed["status"], "proposed");
    let second = task_step(w, "acceptTask", p, &proposed, None).await;
    assert_eq!(second["status"], "open");
    let s = id(&second);

    let body = w.body(&json!({ "level": "task", "dependent_id": s, "prerequisite_id": t }));
    let dependency = w
        .cmd(&format!(
            "api createDependency --project-id {p} --body-file {body} --idempotency-key {}",
            key()
        ))
        .await
        .json();
    let listed = w
        .cmd(&format!(
            "api listDependencies --project-id {p} --level task --scope-id {epic}"
        ))
        .await
        .json();
    assert!(has(&listed, &id(&dependency)));
    let ack = w
        .cmd(&format!(
            "api deleteDependency --project-id {p} --dependency-id {} --if-match {} --idempotency-key {}",
            id(&dependency),
            rev(&dependency),
            key()
        ))
        .await
        .json();
    assert_eq!(ack["ok"], true);

    // Edges change the dependent's revision.
    let second = w
        .cmd(&format!("api getTask --project-id {p} --task-id {s}"))
        .await
        .json();
    let blocked = task_step(w, "blockTask", p, &second, Some("infra")).await;
    assert!(!blocked["blocks"].as_array().unwrap().is_empty());
    task_step(w, "unblockTask", p, &blocked, None).await;

    let scratch = create_task(w, owner, p, epic, "T3").await;
    let cancelled = task_step(w, "cancelTask", p, &scratch, Some("descoped")).await;
    assert_eq!(cancelled["status"], "cancelled");
    let waived = task_step(w, "waiveTask", p, &cancelled, Some("not needed")).await;
    let archived = task_step(w, "archiveTask", p, &waived, Some("cleanup")).await;
    assert_eq!(archived["archived"], true);
    (t, s)
}
