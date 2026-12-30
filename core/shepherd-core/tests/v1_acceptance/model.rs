// Fixed-seed command sequences (plan/14 "Property tests"): a refused command
// leaves every table byte-identical, a replay under the same key adds nothing,
// and the invariants hold after every committed command.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::TimeDelta;
use shepherd_core::error::DomainError;
use shepherd_core::model::{
    Actor, ActorKind, ClaimPhase, Clock, DependencyId, EpicCreate, EpicId, GoalCreate,
    ProjectCreate, ProjectId, ProjectSettings, ReviewPolicy, TaskId, TestClock,
};
use shepherd_core::storage::{Store, testing};
use uuid::Uuid;

use crate::calls::{Call, Effect, run};
use crate::fixtures::{ctx, open_store, register, snapshot};
use crate::invariants::{History, violations};

mod generate;

/// xorshift64*, as in v1_property_invariants: the seed reproduces a failure.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        assert_ne!(seed, 0, "xorshift never leaves the zero state");
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Clone>(&mut self, items: &[T]) -> Option<T> {
        (!items.is_empty()).then(|| items[self.below(items.len())].clone())
    }

    fn policy(&mut self) -> ReviewPolicy {
        [ReviewPolicy::Human, ReviewPolicy::Agent, ReviewPolicy::None][self.below(3)]
    }
}

struct Lease {
    claim: Uuid,
    token: String,
    actor: usize,
    task: TaskId,
    phase: ClaimPhase,
    submission: Option<Uuid>,
}

pub const OWNER: usize = 0;

pub struct World {
    _dir: tempfile::TempDir,
    clock: Arc<TestClock>,
    store: Store,
    actors: Vec<Actor>,
    project: ProjectId,
    epics: Vec<EpicId>,
    dependencies: Vec<DependencyId>,
    leases: Vec<Lease>,
    history: History,
    rng: Rng,
    seed: u64,
    step: usize,
    /// Command label -> (committed, refused).
    pub tally: BTreeMap<&'static str, (u32, u32)>,
}

impl World {
    pub async fn new(seed: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let clock = testing::test_clock();
        let store = open_store(&dir, clock.clone()).await;
        let mut actors = vec![register(&store, clock.now(), ActorKind::Human, "owner").await];
        for i in 0..3 {
            clock.advance(TimeDelta::milliseconds(1));
            actors
                .push(register(&store, clock.now(), ActorKind::Agent, &format!("agent-{i}")).await);
        }
        let mut rng = Rng::new(seed);
        let settings = ProjectSettings {
            proposal_gate: true,
            planning_required: rng.chance(50),
            plan_review: rng.policy(),
            work_review: rng.policy(),
            memory: false,
        };
        let owner = &actors[OWNER];
        let input = ProjectCreate {
            name: "Generated".into(),
            settings: Some(settings),
            ..Default::default()
        };
        let project = store
            .create_project(ctx(owner, clock.now(), None), input)
            .await
            .unwrap();
        let project = project.value.id;
        let mut epics = Vec::new();
        for goal in 0..2 {
            let input = GoalCreate {
                title: format!("Goal {goal}"),
                description: None,
            };
            let goal = store.create_goal(ctx(owner, clock.now(), None), project, input);
            let goal = goal.await.unwrap().value.id;
            for epic in 0..2 {
                let input = EpicCreate {
                    title: format!("Epic {epic}"),
                    description: None,
                };
                let epic = store.create_epic(ctx(owner, clock.now(), None), project, goal, input);
                epics.push(epic.await.unwrap().value.id);
            }
        }
        let mut world = Self {
            _dir: dir,
            clock,
            store,
            actors,
            project,
            epics,
            dependencies: Vec::new(),
            leases: Vec::new(),
            history: History::default(),
            rng,
            seed,
            step: 0,
            tally: BTreeMap::new(),
        };
        // The last epic starts empty, so the owner can complete it explicitly.
        for epic in world.epics.clone().into_iter().take(3) {
            for _ in 0..2 {
                world.create_task(OWNER, epic).await;
            }
        }
        world
    }

    fn at(&self) -> String {
        format!("seed {:#x} step {}", self.seed, self.step)
    }

    /// Sends `call` as `actor`; checks the refusal or the invariants, and
    /// sometimes replays a committed call under its key.
    async fn attempt(&mut self, actor: usize, call: Call, revision: Option<i64>) -> Option<Effect> {
        self.clock.advance(TimeDelta::milliseconds(1));
        let context = ctx(&self.actors[actor], self.clock.now(), revision);
        let before = snapshot(&self.store).await;
        let label = call.label();
        let result = run(&self.store, self.project, context.clone(), &call).await;
        let tally = self.tally.entry(label).or_default();
        match result {
            Ok(effect) => {
                tally.0 += 1;
                self.verify(label).await;
                if self.rng.chance(20) {
                    let committed = snapshot(&self.store).await;
                    let again = run(&self.store, self.project, context, &call).await;
                    let at = self.at();
                    assert_eq!(
                        again.as_ref().ok(),
                        Some(&effect),
                        "{at}: replayed {call:?}"
                    );
                    let after = snapshot(&self.store).await;
                    assert!(after == committed, "{at}: replaying {label} changed state");
                }
                Some(effect)
            }
            Err(DomainError::Storage(err)) => {
                panic!("{}: {label} storage failure {err}", self.at())
            }
            Err(err) => {
                tally.1 += 1;
                let after = snapshot(&self.store).await;
                let at = self.at();
                assert!(
                    after == before,
                    "{at}: refused {call:?} ({err:?}) but changed state"
                );
                None
            }
        }
    }

    async fn verify(&mut self, label: &str) {
        let found = violations(&self.store, self.project, &self.actors, &mut self.history).await;
        assert!(found.is_empty(), "{} after {label}: {found:#?}", self.at());
    }

    async fn ids(&self, sql: &str) -> Vec<String> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .bind(self.project.to_string())
            .fetch_all(self.store.pool())
            .await
            .unwrap()
    }

    async fn revision(&self, table: &str, id: &str) -> i64 {
        let sql = format!("SELECT revision FROM {table} WHERE id = ?1");
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(self.store.pool())
            .await
            .unwrap()
            .unwrap_or(1)
    }

    async fn pick_task(&mut self, condition: &str) -> Option<TaskId> {
        let sql = format!("SELECT id FROM tasks WHERE project_id = ?1 AND ({condition})");
        let ids = self.ids(&sql).await;
        self.rng.pick(&ids).map(|id| id.parse().unwrap())
    }

    /// The current revision, now and then one behind to provoke 412.
    async fn task_revision(&mut self, task: TaskId) -> i64 {
        let current = self.revision("tasks", &task.to_string()).await;
        if self.rng.chance(8) {
            current - 1
        } else {
            current
        }
    }

    fn some_agent(&mut self) -> usize {
        1 + self.rng.below(self.actors.len() - 1)
    }

    fn mostly(&mut self, actor: usize) -> usize {
        if self.rng.chance(85) {
            actor
        } else {
            self.rng.below(self.actors.len())
        }
    }

    async fn create_task(&mut self, actor: usize, epic: EpicId) {
        let call = Call::CreateTask {
            epic,
            planning_required: self.rng.chance(50),
            plan_review: self.rng.policy(),
            work_review: self.rng.policy(),
        };
        self.attempt(actor, call, None).await;
    }
}
