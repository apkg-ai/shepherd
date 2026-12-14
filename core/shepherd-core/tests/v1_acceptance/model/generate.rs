// The step generator: each step picks a command aimed mostly at a resource in
// the state that command needs, so sequences reach review, completion and expiry.

use chrono::TimeDelta;
use shepherd_core::model::{ClaimPhase, DependencyCreate, DocumentKind, EpicId, TaskId};
use uuid::Uuid;

use super::{Lease, OWNER, World};
use crate::calls::{Call, Effect};

impl World {
    pub async fn step(&mut self) {
        self.step += 1;
        match self.rng.below(100) {
            0..=6 => {
                let epic = self.rng.pick(&self.epics.clone()).unwrap();
                let actor = self.rng.below(self.actors.len());
                self.create_task(actor, epic).await;
            }
            7..=12 => {
                if let Some(task) = self.pick_task("status = 'proposed'").await {
                    let revision = self.task_revision(task).await;
                    let actor = self.mostly(OWNER);
                    self.attempt(actor, Call::AcceptTask(task), Some(revision))
                        .await;
                }
            }
            13..=20 => self.add_dependency().await,
            21..=23 => {
                if let Some(id) = self.rng.pick(&self.dependencies.clone()) {
                    let text = id.to_string();
                    let revision = self
                        .revision("task_dependencies", &text)
                        .await
                        .max(self.revision("epic_dependencies", &text).await);
                    let actor = self.mostly(OWNER);
                    self.attempt(actor, Call::DeleteDependency(id), Some(revision))
                        .await;
                }
            }
            24..=38 => self.claim().await,
            39..=58 => self.progress().await,
            59..=67 => self.review().await,
            68..=70 => self.withdraw().await,
            71..=80 => self.task_lifecycle().await,
            81..=85 => self.epic_lifecycle().await,
            86..=94 => {
                let seconds = if self.rng.chance(20) {
                    301 + self.rng.below(700)
                } else {
                    1 + self.rng.below(60)
                };
                self.clock.advance(TimeDelta::seconds(seconds as i64));
            }
            _ => {
                self.store.sweep_expired_claims(100).await.unwrap();
                self.verify("sweep").await;
            }
        }
    }

    async fn add_dependency(&mut self) {
        let actor = self.rng.below(self.actors.len());
        let input = if self.rng.chance(70) {
            let Some(dependent) = self.pick_task("1").await else {
                return;
            };
            // Mostly within one epic, sometimes across to provoke scope_mismatch.
            let condition = if self.rng.chance(75) {
                format!("epic_id = (SELECT epic_id FROM tasks WHERE id = '{dependent}')")
            } else {
                "1".to_string()
            };
            let Some(prerequisite) = self.pick_task(&condition).await else {
                return;
            };
            DependencyCreate::Task {
                dependent_id: dependent,
                prerequisite_id: prerequisite,
            }
        } else {
            let epics = self.epics.clone();
            DependencyCreate::Epic {
                dependent_id: self.rng.pick(&epics).unwrap(),
                prerequisite_id: self.rng.pick(&epics).unwrap(),
            }
        };
        if let Some(Effect::Dependency(id)) = self
            .attempt(actor, Call::CreateDependency(input), None)
            .await
        {
            self.dependencies.push(id);
        }
    }

    async fn claim(&mut self) {
        let condition = if self.rng.chance(75) {
            "status IN ('open', 'active') AND phase IN ('planning', 'execution')"
        } else {
            "1"
        };
        let Some(task) = self.pick_task(condition).await else {
            return;
        };
        let planning = self.task_phase(task).await == "planning";
        let phase = if planning != self.rng.chance(10) {
            ClaimPhase::Plan
        } else {
            ClaimPhase::Execute
        };
        let actor = if self.rng.chance(80) {
            self.some_agent()
        } else {
            OWNER
        };
        let revision = self.task_revision(task).await;
        let call = Call::Claim {
            task,
            phase,
            submission: None,
        };
        if let Some(Effect::Lease { claim, token }) =
            self.attempt(actor, call, Some(revision)).await
        {
            self.leases.push(Lease {
                claim,
                token,
                actor,
                task,
                phase,
                submission: None,
            });
        }
    }

    async fn task_phase(&self, task: TaskId) -> String {
        sqlx::query_scalar("SELECT phase FROM tasks WHERE id = ?1")
            .bind(task.to_string())
            .fetch_one(self.store.pool())
            .await
            .unwrap()
    }

    /// Moves a held lease on: its output and report, a renewal or a release.
    async fn progress(&mut self) {
        if self.leases.is_empty() {
            return;
        }
        let index = self.rng.below(self.leases.len());
        let (claim, token, actor, task, phase, submission) = {
            let l = &self.leases[index];
            (
                l.claim,
                l.token.clone(),
                l.actor,
                l.task,
                l.phase,
                l.submission,
            )
        };
        let roll = self.rng.below(100);
        let call = match (phase, roll) {
            (ClaimPhase::Review, 0..=74) => Call::Review {
                submission: submission.unwrap(),
                approve: self.rng.chance(70),
                lease: Some((claim, token)),
            },
            (ClaimPhase::Review, _) | (_, 85..) => Call::Release { claim, token },
            (_, 70..=84) => Call::Renew { claim, token },
            (_, 55..=69) => Call::Report {
                claim,
                token,
                succeeded: false,
                revisions: Vec::new(),
            },
            (ClaimPhase::Plan, _) => {
                let made = Call::CreateDocument {
                    task,
                    kind: DocumentKind::Plan,
                };
                let Some(Effect::Revision(revision)) = self.attempt(actor, made, None).await else {
                    return;
                };
                let current = self.task_revision(task).await;
                self.attempt(actor, Call::SelectPlan { task, revision }, Some(current))
                    .await;
                Call::Report {
                    claim,
                    token,
                    succeeded: true,
                    revisions: vec![revision],
                }
            }
            (ClaimPhase::Execute, _) => {
                let made = Call::CreateDocument {
                    task,
                    kind: DocumentKind::Finding,
                };
                let Some(Effect::Revision(revision)) = self.attempt(actor, made, None).await else {
                    return;
                };
                Call::Report {
                    claim,
                    token,
                    succeeded: true,
                    revisions: vec![revision],
                }
            }
        };
        let revision = match &call {
            Call::Review { submission, .. } => {
                Some(self.revision("submissions", &submission.to_string()).await)
            }
            _ => None,
        };
        let renewing = matches!(call, Call::Renew { .. });
        let done = self.attempt(actor, call, revision).await.is_some();
        // A lease that committed its end, or was refused, is not tried again.
        if !(done && renewing) {
            self.leases.remove(index);
        }
    }

    async fn pending(&mut self) -> Option<(Uuid, TaskId, String, usize)> {
        let rows: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT s.id, s.task_id, s.policy, s.producer_id FROM submissions s \
             JOIN tasks t ON t.id = s.task_id WHERE t.project_id = ?1 AND s.status = 'pending'",
        )
        .bind(self.project.to_string())
        .fetch_all(self.store.pool())
        .await
        .unwrap();
        let (id, task, policy, producer) = self.rng.pick(&rows)?;
        let producer = self
            .actors
            .iter()
            .position(|a| a.id.to_string() == producer)
            .unwrap();
        Some((id.parse().unwrap(), task.parse().unwrap(), policy, producer))
    }

    async fn review(&mut self) {
        let Some((submission, task, policy, producer)) = self.pending().await else {
            return;
        };
        if policy == "agent" {
            // Any agent, the producer included, may try for the review claim.
            let actor = self.some_agent();
            let revision = self.task_revision(task).await;
            let call = Call::Claim {
                task,
                phase: ClaimPhase::Review,
                submission: Some(submission),
            };
            if let Some(Effect::Lease { claim, token }) =
                self.attempt(actor, call, Some(revision)).await
            {
                self.leases.push(Lease {
                    claim,
                    token,
                    actor,
                    task,
                    phase: ClaimPhase::Review,
                    submission: Some(submission),
                });
            }
        } else {
            let actor = if self.rng.chance(85) { OWNER } else { producer };
            let revision = self.revision("submissions", &submission.to_string()).await;
            let call = Call::Review {
                submission,
                approve: self.rng.chance(70),
                lease: None,
            };
            self.attempt(actor, call, Some(revision)).await;
        }
    }

    async fn withdraw(&mut self) {
        let Some((submission, _, _, producer)) = self.pending().await else {
            return;
        };
        let actor = match self.rng.below(10) {
            0..=4 => producer,
            5..=7 => OWNER,
            _ => self.some_agent(),
        };
        let revision = self.revision("submissions", &submission.to_string()).await;
        self.attempt(actor, Call::Withdraw(submission), Some(revision))
            .await;
    }

    async fn task_lifecycle(&mut self) {
        let (condition, make): (&str, fn(TaskId) -> Call) = match self.rng.below(5) {
            0 => ("block_actor_id IS NULL", Call::BlockTask),
            1 => ("block_actor_id IS NOT NULL", Call::UnblockTask),
            2 => ("status NOT IN ('done', 'cancelled')", Call::CancelTask),
            3 => ("status = 'cancelled'", Call::WaiveTask),
            _ => (
                "status IN ('done', 'cancelled') AND archived = 0",
                Call::ArchiveTask,
            ),
        };
        let Some(task) = self.pick_task(condition).await else {
            return;
        };
        let call = make(task);
        let actor = match call {
            Call::BlockTask(_) => self.rng.below(self.actors.len()),
            _ => self.mostly(OWNER),
        };
        let revision = self.task_revision(task).await;
        self.attempt(actor, call, Some(revision)).await;
    }

    async fn epic_lifecycle(&mut self) {
        let (condition, make): (&str, fn(EpicId) -> Call) = match self.rng.below(10) {
            0..=2 => ("block_actor_id IS NULL", Call::BlockEpic),
            3..=5 => ("block_actor_id IS NOT NULL", Call::UnblockEpic),
            6 => ("status NOT IN ('done', 'cancelled')", Call::CancelEpic),
            _ => (
                "NOT EXISTS (SELECT 1 FROM tasks t WHERE t.epic_id = epics.id \
                 AND t.waiver_actor_id IS NULL)",
                Call::CompleteEpic,
            ),
        };
        let sql = format!("SELECT id FROM epics WHERE project_id = ?1 AND ({condition})");
        let ids = self.ids(&sql).await;
        let epic = match self.rng.pick(&ids) {
            Some(id) if self.rng.chance(85) => id.parse().unwrap(),
            _ => self.rng.pick(&self.epics.clone()).unwrap(),
        };
        let call = make(epic);
        // Recorded before the invariants run on the committed completion.
        let explicit = matches!(call, Call::CompleteEpic(_))
            && self.history.explicitly_completed.insert(epic.to_string());
        let revision = self.revision("epics", &epic.to_string()).await;
        let actor = self.mostly(OWNER);
        if self.attempt(actor, call, Some(revision)).await.is_none() && explicit {
            self.history.explicitly_completed.remove(&epic.to_string());
        }
    }
}
