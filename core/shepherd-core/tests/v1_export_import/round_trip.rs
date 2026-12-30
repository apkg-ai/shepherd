use std::collections::{BTreeSet, HashMap};
use std::fmt::Debug;

use chrono::TimeDelta;
use shepherd_core::commands::CommandContext;
use shepherd_core::model::{
    Clock, DependencyCreate, DependencyLevel, DocumentKind, DocumentOwner, ProjectId, ReviewPolicy,
    TaskId, TaskStatus,
};
use uuid::Uuid;

use crate::export::{Exported, export_all};
use crate::fixtures::*;
use crate::importing::{Body, id_map, imported};

// xorshift64*: deterministic, so a failing seed reproduces exactly.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn below(&mut self, bound: u64) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D) % bound
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

async fn depend(s: &Setup, project: ProjectId, edge: DependencyCreate) {
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .create_dependency(ctx(&s.owner, s.clock.now(), None), project, edge)
        .await
        .unwrap();
}

async fn document(s: &Setup, rng: &mut Rng, project: ProjectId, owner: DocumentOwner) {
    let kind = [
        DocumentKind::Brief,
        DocumentKind::Note,
        DocumentKind::Finding,
    ][rng.below(3) as usize];
    let created = create_document(s, project, owner, kind, "first").await;
    for revision in 0..rng.below(3) {
        let body = format!("revision {revision}");
        add_revision(s, &s.owner, project, &created, revision as i64 + 1, &body).await;
    }
}

async fn task_ctx(s: &Setup, task: TaskId) -> CommandContext {
    s.clock.advance(TimeDelta::milliseconds(2));
    let revision = task_revision(&s.store, task).await;
    ctx(&s.owner, s.clock.now(), Some(revision))
}

/// Leaves a task open, blocked, cancelled, or cancelled then archived.
async fn settle(s: &Setup, rng: &mut Rng, project: ProjectId, task: TaskId) {
    let roll = rng.below(100);
    let reason = || "settled by the generator".to_string();
    if roll < 15 {
        let ctx = task_ctx(s, task).await;
        s.store
            .block_task(ctx, project, task, reason())
            .await
            .unwrap();
    } else if roll < 45 {
        let ctx = task_ctx(s, task).await;
        s.store
            .cancel_task(ctx, project, task, reason())
            .await
            .unwrap();
        if roll >= 30 {
            let ctx = task_ctx(s, task).await;
            s.store
                .archive_task(ctx, project, task, reason())
                .await
                .unwrap();
        }
    }
}

/// Goals, epics and tasks with both dependency levels, documents with revisions and settled tasks.
async fn generated_project(s: &Setup, rng: &mut Rng) -> ProjectId {
    let project = create_project(s, "Generated").await.id;
    for g in 0..1 + rng.below(3) {
        let goal = create_goal(s, project, &format!("goal {g}")).await;
        let mut epics = Vec::new();
        for e in 0..rng.below(4) {
            let epic = create_epic(s, project, goal, &format!("epic {g}.{e}")).await;
            let mut tasks = Vec::new();
            for t in 0..rng.below(5) {
                let task = create_task_full(
                    s,
                    project,
                    epic.id,
                    &format!("task {g}.{e}.{t}"),
                    rng.chance(30),
                    ReviewPolicy::Human,
                    ReviewPolicy::Agent,
                )
                .await;
                for &prerequisite in &tasks {
                    if rng.chance(30) {
                        let edge = DependencyCreate::Task {
                            dependent_id: task.id,
                            prerequisite_id: prerequisite,
                        };
                        depend(s, project, edge).await;
                    }
                }
                if rng.chance(25) {
                    document(s, rng, project, DocumentOwner::Task(task.id)).await;
                }
                tasks.push(task.id);
            }
            for &prerequisite in &epics {
                if rng.chance(30) {
                    let edge = DependencyCreate::Epic {
                        dependent_id: epic.id,
                        prerequisite_id: prerequisite,
                    };
                    depend(s, project, edge).await;
                }
            }
            if rng.chance(25) {
                document(s, rng, project, DocumentOwner::Epic(epic.id)).await;
            }
            for task in tasks {
                settle(s, rng, project, task).await;
            }
            epics.push(epic.id);
        }
    }
    if rng.chance(50) {
        document(s, rng, project, DocumentOwner::Project(project)).await;
    }
    project
}

/// Each record's Debug text with every mapped UUID replaced, as a sorted multiset.
fn records<T: Debug>(items: &[T], map: &HashMap<Uuid, Uuid>) -> Vec<String> {
    let mut lines: Vec<String> = items
        .iter()
        .map(|item| {
            map.iter().fold(format!("{item:?}"), |text, (old, new)| {
                text.replace(&old.to_string(), &new.to_string())
            })
        })
        .collect();
    lines.sort();
    lines
}

/// Every section but actors, whose import revokes them (plan/13).
fn sections(e: &Exported, map: &HashMap<Uuid, Uuid>) -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("project", records(e.project.as_slice(), map)),
        ("goals", records(&e.goals, map)),
        ("epics", records(&e.epics, map)),
        ("tasks", records(&e.tasks, map)),
        ("task_types", records(&e.task_types, map)),
        ("dependencies", records(&e.dependencies, map)),
        ("documents", records(&e.documents, map)),
        ("revisions", records(&e.revisions, map)),
        ("sessions", records(&e.sessions, map)),
        ("submissions", records(&e.submissions, map)),
        ("reviews", records(&e.reviews, map)),
    ]
}

fn identities(e: &Exported, map: &HashMap<Uuid, Uuid>) -> BTreeSet<(Uuid, String)> {
    e.actors
        .iter()
        .map(|actor| {
            let id = actor.id.as_uuid();
            (
                *map.get(&id).unwrap_or(&id),
                format!("{:?} {}", actor.kind, actor.label),
            )
        })
        .collect()
}

/// The shapes the seeds must reach between them, so a weakened generator fails loudly.
fn shapes(e: &Exported) -> BTreeSet<&'static str> {
    let mut seen = BTreeSet::new();
    for view in &e.tasks {
        let task = &view.task;
        if task.block.is_some() {
            seen.insert("blocked task");
        }
        if task.status == TaskStatus::Cancelled {
            seen.insert("cancelled task");
        }
        if task.archived {
            seen.insert("archived task");
        }
    }
    for dependency in &e.dependencies {
        seen.insert(match dependency.level {
            DependencyLevel::Task => "task dependency",
            DependencyLevel::Epic => "epic dependency",
        });
    }
    if e.revisions.len() > e.documents.len() {
        seen.insert("revised document");
    }
    seen
}

#[tokio::test]
async fn export_import_export_round_trips_modulo_documented_resets() {
    let mut seen = BTreeSet::new();
    for seed in 1..=12_u64 {
        let mut rng = Rng::new(0x5EED_0029 ^ seed);
        let source = setup().await;
        let project = generated_project(&source, &mut rng).await;
        let first = export_all(&source, project).await;
        seen.extend(shapes(&first));

        let target = setup().await;
        target.clock.advance(TimeDelta::days(1));
        let copy = imported(&target, &Body::from(&first)).await;
        let map = id_map(&target, copy).await;
        let second = export_all(&target, copy).await;

        let unchanged = HashMap::new();
        for ((name, expected), (_, actual)) in sections(&first, &map)
            .into_iter()
            .zip(sections(&second, &unchanged))
        {
            assert_eq!(actual, expected, "seed {seed}: {name}");
        }
        // The re-export also carries the importing owner, whom the
        // system.import events name.
        let mut actual = identities(&second, &unchanged);
        let importer = (
            target.owner.id.as_uuid(),
            format!("{:?} {}", target.owner.kind, target.owner.label),
        );
        assert!(
            actual.remove(&importer),
            "seed {seed}: the importer is exported"
        );
        assert_eq!(actual, identities(&first, &map), "seed {seed}: actors");
        assert!(
            second
                .actors
                .iter()
                .filter(|actor| actor.id != target.owner.id)
                .all(|actor| actor.revoked),
            "seed {seed}: imported actors are revoked"
        );
    }
    assert_eq!(
        seen,
        BTreeSet::from([
            "archived task",
            "blocked task",
            "cancelled task",
            "epic dependency",
            "revised document",
            "task dependency",
        ])
    );
}

#[tokio::test]
async fn pull_request_and_client_session_round_trip_through_export_and_import() {
    use shepherd_core::model::{ClaimPhase, SessionOutcome, TaskTypePatch};

    let source = setup().await;
    let project = create_project(&source, "Flagged").await.id;
    let goal = create_goal(&source, project, "G").await;
    let epic = create_epic(&source, project, goal, "E").await;
    let task = create_task_full(
        &source,
        project,
        epic.id,
        "T",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await;

    // Flag the builtin code type through the command.
    let code_id: String =
        sqlx::query_scalar("SELECT id FROM task_types WHERE project_id = ?1 AND key = 'code'")
            .bind(project.to_string())
            .fetch_one(source.store.pool())
            .await
            .unwrap();
    let code_id = shepherd_core::model::TaskTypeId::from_uuid(code_id.parse().unwrap());
    source
        .store
        .update_task_type(
            ctx(&source.owner, source.clock.now(), Some(1)),
            project,
            code_id,
            TaskTypePatch {
                requires_pull_request: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    // A successful execute report carrying the PR URL and the client session.
    let finding = create_document(
        &source,
        project,
        DocumentOwner::Task(task.id),
        DocumentKind::Finding,
        "evidence",
    )
    .await;
    let grant = claim(
        &source,
        &source.owner,
        project,
        task.id,
        ClaimPhase::Execute,
    )
    .await;
    source
        .store
        .report_claim(
            ctx(&source.owner, source.clock.now(), None),
            project,
            grant.claim.id,
            &grant.lease_token,
            shepherd_core::model::ReportInput {
                outcome: SessionOutcome::Succeeded,
                summary: "done".into(),
                failure_reason: String::new(),
                pull_request_url: Some("https://example.com/pr/7".into()),
                client: Some("vibe".into()),
                client_session_id: Some("01994a00-0000-7000-8000-000000000001".into()),
                learnings: None,
                document_revision_ids: vec![finding.latest_revision_id.as_uuid()],
                links: serde_json::json!([]),
            },
            "report-hash",
        )
        .await
        .unwrap();

    let first = export_all(&source, project).await;
    let flagged = first.task_types.iter().find(|t| t.key == "code").unwrap();
    assert!(flagged.requires_pull_request);
    assert_eq!(first.sessions.len(), 1);
    assert_eq!(
        first.sessions[0].pull_request_url,
        "https://example.com/pr/7"
    );
    assert_eq!(first.sessions[0].client, "vibe");
    assert_eq!(
        first.sessions[0].client_session_id,
        "01994a00-0000-7000-8000-000000000001"
    );

    // Import into a fresh store and export again: both fields survive.
    let target = setup().await;
    target.clock.advance(TimeDelta::days(1));
    let copy = imported(&target, &Body::from(&first)).await;
    let second = export_all(&target, copy).await;
    let flagged = second.task_types.iter().find(|t| t.key == "code").unwrap();
    assert!(flagged.requires_pull_request);
    assert_eq!(second.sessions.len(), 1);
    assert_eq!(
        second.sessions[0].pull_request_url,
        "https://example.com/pr/7"
    );
    assert_eq!(second.sessions[0].client, "vibe");
    assert_eq!(
        second.sessions[0].client_session_id,
        "01994a00-0000-7000-8000-000000000001"
    );
}

#[tokio::test]
async fn learnings_and_memory_round_trip_through_export_and_import() {
    use shepherd_core::model::{ClaimPhase, ProjectPatch, ProjectSettings, SessionOutcome};

    let source = setup().await;
    let project = create_project(&source, "Memory").await.id;
    // Memory off through the command, like an owner would.
    source
        .store
        .update_project(
            ctx(&source.owner, source.clock.now(), Some(1)),
            project,
            ProjectPatch {
                settings: Some(ProjectSettings {
                    memory: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let goal = create_goal(&source, project, "G").await;
    let epic = create_epic(&source, project, goal, "E").await;
    let task = create_task_full(
        &source,
        project,
        epic.id,
        "T",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await;
    let finding = create_document(
        &source,
        project,
        DocumentOwner::Task(task.id),
        DocumentKind::Finding,
        "evidence",
    )
    .await;
    let grant = claim(
        &source,
        &source.owner,
        project,
        task.id,
        ClaimPhase::Execute,
    )
    .await;
    source
        .store
        .report_claim(
            ctx(&source.owner, source.clock.now(), None),
            project,
            grant.claim.id,
            &grant.lease_token,
            shepherd_core::model::ReportInput {
                outcome: SessionOutcome::Succeeded,
                summary: "done".into(),
                failure_reason: String::new(),
                pull_request_url: None,
                client: None,
                client_session_id: None,
                learnings: Some("what the next task should know".into()),
                document_revision_ids: vec![finding.latest_revision_id.as_uuid()],
                links: serde_json::json!([]),
            },
            "report-hash",
        )
        .await
        .unwrap();

    let first = export_all(&source, project).await;
    assert!(!first.project.as_ref().unwrap().settings.memory);
    assert_eq!(first.sessions.len(), 1);
    assert_eq!(
        first.sessions[0].learnings,
        "what the next task should know"
    );

    // Import into a fresh store and export again: both survive.
    let target = setup().await;
    target.clock.advance(TimeDelta::days(1));
    let copy = imported(&target, &Body::from(&first)).await;
    let second = export_all(&target, copy).await;
    assert!(!second.project.as_ref().unwrap().settings.memory);
    assert_eq!(second.sessions.len(), 1);
    assert_eq!(
        second.sessions[0].learnings,
        "what the next task should know"
    );
}

#[tokio::test]
async fn memory_document_and_runs_last_round_trip_through_export_and_import() {
    use shepherd_core::model::{DocumentOwnerKind, TaskTypeCreate};

    let source = setup().await;
    let project = create_project(&source, "Memory").await.id;
    let goal = create_goal(&source, project, "G").await;
    let epic = create_epic(&source, project, goal, "E").await;
    create_task_full(
        &source,
        project,
        epic.id,
        "T",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await;
    // A custom runs-last type alongside the built-in memory type.
    source
        .store
        .create_task_type(
            ctx(&source.owner, source.clock.now(), None),
            project,
            TaskTypeCreate {
                key: "wrap".to_string(),
                label: "Wrap".to_string(),
                requires_pull_request: None,
                runs_last: Some(true),
            },
        )
        .await
        .unwrap();
    // The project memory document with two revisions.
    let memory = create_document(
        &source,
        project,
        DocumentOwner::Project(project),
        DocumentKind::Memory,
        "v1",
    )
    .await;
    add_revision(&source, &source.owner, project, &memory, 1, "v2").await;

    let first = export_all(&source, project).await;
    let exported_memory = first
        .documents
        .iter()
        .find(|doc| doc.kind == DocumentKind::Memory)
        .expect("the memory document is exported");
    assert_eq!(exported_memory.owner_kind, DocumentOwnerKind::Project);
    assert_eq!(exported_memory.owner_id, project.as_uuid());
    assert_eq!(
        first
            .revisions
            .iter()
            .filter(|revision| revision.document_id == memory.id)
            .count(),
        2
    );
    for key in ["memory", "wrap"] {
        assert!(
            first
                .task_types
                .iter()
                .find(|t| t.key == key)
                .unwrap()
                .runs_last,
            "{key} keeps runs_last"
        );
    }
    assert!(
        !first
            .task_types
            .iter()
            .find(|t| t.key == "code")
            .unwrap()
            .runs_last
    );

    // Import into a fresh store and export again: everything survives.
    let target = setup().await;
    target.clock.advance(TimeDelta::days(1));
    let copy = imported(&target, &Body::from(&first)).await;
    let map = id_map(&target, copy).await;
    let second = export_all(&target, copy).await;
    let new_memory = map[&memory.id.as_uuid()];
    let reexported = second
        .documents
        .iter()
        .find(|doc| doc.id.as_uuid() == new_memory)
        .expect("the memory document is re-exported");
    assert_eq!(reexported.kind, DocumentKind::Memory);
    assert_eq!(reexported.owner_kind, DocumentOwnerKind::Project);
    assert_eq!(
        second
            .revisions
            .iter()
            .filter(|revision| revision.document_id.as_uuid() == new_memory)
            .count(),
        2
    );
    for key in ["memory", "wrap"] {
        assert!(
            second
                .task_types
                .iter()
                .find(|t| t.key == key)
                .unwrap()
                .runs_last,
            "{key} keeps runs_last after import"
        );
    }
}
