// The plan/14 property invariants, read straight from the tables after every
// committed command.

use std::collections::{BTreeMap, BTreeSet};

use shepherd_core::model::{Actor, ProjectId};
use shepherd_core::queries::{ListParams, WorkFilters, WorkPhase};
use shepherd_core::storage::Store;

/// What earlier steps observed and later states must still honour.
#[derive(Default)]
pub struct History {
    /// Task or epic id -> the terminal status it reached.
    pub terminal: BTreeMap<String, String>,
    pub explicitly_completed: BTreeSet<String>,
    /// Document revision id -> body when first seen.
    pub revisions: BTreeMap<String, String>,
}

async fn ids(store: &Store, sql: &str) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_all(store.pool())
        .await
        .unwrap()
}

/// Each query lists the ids that break the named rule.
const VIOLATIONS: &[(&str, &str)] = &[
    (
        "task owned outside its epic's project",
        "SELECT t.id FROM tasks t JOIN epics e ON e.id = t.epic_id \
         WHERE e.project_id != t.project_id",
    ),
    (
        "epic owned outside its goal's project",
        "SELECT e.id FROM epics e JOIN goals g ON g.id = e.goal_id \
         WHERE g.project_id != e.project_id",
    ),
    (
        "task dependency crosses epics",
        "SELECT d.id FROM task_dependencies d JOIN tasks a ON a.id = d.dependent_id \
         JOIN tasks b ON b.id = d.prerequisite_id WHERE a.epic_id != b.epic_id",
    ),
    (
        "epic dependency crosses goals",
        "SELECT d.id FROM epic_dependencies d JOIN epics a ON a.id = d.dependent_id \
         JOIN epics b ON b.id = d.prerequisite_id WHERE a.goal_id != b.goal_id",
    ),
    (
        "task dependency cycle",
        "WITH RECURSIVE reach(start, node) AS ( \
           SELECT dependent_id, prerequisite_id FROM task_dependencies \
           UNION SELECT r.start, d.prerequisite_id FROM reach r \
           JOIN task_dependencies d ON d.dependent_id = r.node) \
         SELECT DISTINCT start FROM reach WHERE start = node",
    ),
    (
        "epic dependency cycle",
        "WITH RECURSIVE reach(start, node) AS ( \
           SELECT dependent_id, prerequisite_id FROM epic_dependencies \
           UNION SELECT r.start, d.prerequisite_id FROM reach r \
           JOIN epic_dependencies d ON d.dependent_id = r.node) \
         SELECT DISTINCT start FROM reach WHERE start = node",
    ),
    (
        "more than one active claim on a task",
        "SELECT task_id FROM claims WHERE status = 'active' \
         GROUP BY task_id HAVING COUNT(*) > 1",
    ),
    (
        "active claim on terminal work",
        "SELECT c.id FROM claims c JOIN tasks t ON t.id = c.task_id \
         WHERE c.status = 'active' AND t.status IN ('done', 'cancelled')",
    ),
    (
        "active claim for another phase",
        "SELECT c.id FROM claims c JOIN tasks t ON t.id = c.task_id \
         WHERE c.status = 'active' AND NOT ( \
           (c.phase = 'plan' AND t.phase = 'planning') \
           OR (c.phase = 'execute' AND t.phase = 'execution') \
           OR (c.phase = 'review' AND t.phase IN ('plan_review', 'work_review')))",
    ),
    (
        "accepted plan is not the selected revision of an accepted plan submission",
        "SELECT t.id FROM tasks t JOIN submissions s ON s.id = t.accepted_plan_submission_id \
         WHERE s.status != 'accepted' OR s.kind != 'plan' OR s.task_id != t.id \
         OR t.selected_plan_revision_id IS NULL \
         OR NOT EXISTS (SELECT 1 FROM json_each(s.document_revision_ids) j \
                        WHERE j.value = t.selected_plan_revision_id)",
    ),
    (
        "pending submission on terminal work",
        "SELECT s.id FROM submissions s JOIN tasks t ON t.id = s.task_id \
         WHERE s.status = 'pending' AND t.status IN ('done', 'cancelled')",
    ),
    (
        "more than one pending submission on a task",
        "SELECT task_id FROM submissions WHERE status = 'pending' \
         GROUP BY task_id HAVING COUNT(*) > 1",
    ),
    (
        "review phase without its pending submission",
        "SELECT t.id FROM tasks t WHERE t.phase IN ('plan_review', 'work_review') \
         AND NOT EXISTS (SELECT 1 FROM submissions s WHERE s.task_id = t.id \
           AND s.status = 'pending' \
           AND s.kind = CASE t.phase WHEN 'plan_review' THEN 'plan' ELSE 'work' END)",
    ),
    (
        "attempt count is not the number of execute reports",
        "SELECT t.id FROM tasks t WHERE t.attempt_count != \
         (SELECT COUNT(*) FROM sessions s WHERE s.task_id = t.id AND s.phase = 'execute')",
    ),
    (
        "agent review by the producer",
        "SELECT r.id FROM reviews r JOIN submissions s ON s.id = r.submission_id \
         WHERE r.actor_id = s.producer_id AND s.policy = 'agent'",
    ),
    (
        "done epic with an unfinished required task",
        "SELECT e.id FROM epics e WHERE e.status = 'done' \
         AND EXISTS (SELECT 1 FROM tasks t WHERE t.epic_id = e.id \
              AND t.waiver_actor_id IS NULL AND t.status != 'done')",
    ),
    (
        "unblocked accepted epic left open with all required tasks done",
        "SELECT e.id FROM epics e WHERE e.status IN ('open', 'active') \
         AND e.block_actor_id IS NULL AND e.archived = 0 \
         AND NOT EXISTS (SELECT 1 FROM epic_dependencies d JOIN epics p \
           ON p.id = d.prerequisite_id WHERE d.dependent_id = e.id AND p.status != 'done') \
         AND (SELECT COUNT(*) FROM tasks t WHERE t.epic_id = e.id \
              AND t.waiver_actor_id IS NULL) > 0 \
         AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.epic_id = e.id \
              AND t.waiver_actor_id IS NULL AND t.status != 'done')",
    ),
];

pub async fn violations(
    store: &Store,
    project: ProjectId,
    actors: &[Actor],
    history: &mut History,
) -> Vec<String> {
    let mut found = Vec::new();
    for (rule, sql) in VIOLATIONS {
        for id in ids(store, sql).await {
            found.push(format!("{rule}: {id}"));
        }
    }

    // Only the owner completes an epic with no required task, empty or all waived.
    for id in ids(
        store,
        "SELECT e.id FROM epics e WHERE e.status = 'done' \
         AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.epic_id = e.id AND t.waiver_actor_id IS NULL)",
    )
    .await
    {
        if !history.explicitly_completed.contains(&id) {
            found.push(format!("epic done with no required task: {id}"));
        }
    }

    // Terminal work never reopens.
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, status FROM tasks WHERE status IN ('done', 'cancelled') \
         UNION ALL SELECT id, status FROM epics WHERE status IN ('done', 'cancelled')",
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    let now_terminal: BTreeMap<String, String> = rows.into_iter().collect();
    for (id, status) in &history.terminal {
        if now_terminal.get(id) != Some(status) {
            found.push(format!("terminal {status} work reopened: {id}"));
        }
    }
    history.terminal = now_terminal;

    // Revisions are immutable.
    let bodies: Vec<(String, String)> = sqlx::query_as("SELECT id, body FROM document_revisions")
        .fetch_all(store.pool())
        .await
        .unwrap();
    for (id, body) in bodies {
        match history.revisions.get(&id) {
            Some(seen) if *seen != body => found.push(format!("revision changed: {id}")),
            Some(_) => {}
            None => {
                history.revisions.insert(id, body);
            }
        }
    }

    found.extend(unsound_work(store, project, actors).await);
    found
}

/// Every task offered for execution passes every gate when read directly.
async fn unsound_work(store: &Store, project: ProjectId, actors: &[Actor]) -> Vec<String> {
    let now = store
        .clock()
        .now()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut found = Vec::new();
    for actor in actors {
        let params = ListParams {
            limit: Some(200),
            ..Default::default()
        };
        let page = store
            .list_work(
                actor,
                &project,
                WorkPhase::Execute,
                &WorkFilters::default(),
                &params,
            )
            .await
            .unwrap();
        for view in page.items {
            let id = view.task.id.to_string();
            let blockers: i64 = sqlx::query_scalar(
                "SELECT \
                   (t.status NOT IN ('open', 'active')) + (t.phase != 'execution') \
                   + (t.archived = 1) + (t.block_actor_id IS NOT NULL) \
                   + (e.status NOT IN ('open', 'active')) + (e.block_actor_id IS NOT NULL) \
                   + (SELECT COUNT(*) FROM claims c WHERE c.task_id = t.id \
                      AND c.status = 'active' AND c.expires_at > ?2) \
                   + (SELECT COUNT(*) FROM task_dependencies d JOIN tasks p \
                      ON p.id = d.prerequisite_id WHERE d.dependent_id = t.id \
                      AND p.status != 'done') \
                   + (SELECT COUNT(*) FROM epic_dependencies d JOIN epics p \
                      ON p.id = d.prerequisite_id WHERE d.dependent_id = e.id \
                      AND p.status != 'done') \
                 FROM tasks t JOIN epics e ON e.id = t.epic_id WHERE t.id = ?1",
            )
            .bind(&id)
            .bind(&now)
            .fetch_one(store.pool())
            .await
            .unwrap();
            if blockers > 0 {
                found.push(format!("work offered to {} but gated: {id}", actor.label));
            }
        }
    }
    found
}
