use shepherd_core::commands::CommandContext;
use shepherd_core::error::DomainError;
use shepherd_core::model::{
    ClaimInput, ClaimPhase, DependencyCreate, DependencyId, DocumentCreate, DocumentKind,
    DocumentOwner, EpicId, ProjectId, RenewInput, ReportInput, ReviewDecision, ReviewInput,
    ReviewPolicy, SelectPlanInput, SessionOutcome, TaskCreate, TaskId,
};
use shepherd_core::storage::Store;
use uuid::Uuid;

/// One public command with its arguments, so it can be sent again under the
/// same idempotency key.
#[derive(Clone, Debug)]
pub enum Call {
    CreateTask {
        epic: EpicId,
        planning_required: bool,
        plan_review: ReviewPolicy,
        work_review: ReviewPolicy,
    },
    AcceptTask(TaskId),
    CreateDependency(DependencyCreate),
    DeleteDependency(DependencyId),
    Claim {
        task: TaskId,
        phase: ClaimPhase,
        submission: Option<Uuid>,
    },
    Renew {
        claim: Uuid,
        token: String,
    },
    Release {
        claim: Uuid,
        token: String,
    },
    CreateDocument {
        task: TaskId,
        kind: DocumentKind,
    },
    SelectPlan {
        task: TaskId,
        revision: Uuid,
    },
    Report {
        claim: Uuid,
        token: String,
        succeeded: bool,
        revisions: Vec<Uuid>,
    },
    Review {
        submission: Uuid,
        approve: bool,
        lease: Option<(Uuid, String)>,
    },
    Withdraw(Uuid),
    BlockTask(TaskId),
    UnblockTask(TaskId),
    CancelTask(TaskId),
    WaiveTask(TaskId),
    ArchiveTask(TaskId),
    BlockEpic(EpicId),
    UnblockEpic(EpicId),
    CancelEpic(EpicId),
    CompleteEpic(EpicId),
}

/// What a committed command produced, compared against its replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Task(TaskId),
    Dependency(DependencyId),
    Lease { claim: Uuid, token: String },
    Revision(Uuid),
    Resource(String),
}

fn reason() -> String {
    "acceptance".to_string()
}

pub async fn run(
    store: &Store,
    project: ProjectId,
    ctx: CommandContext,
    call: &Call,
) -> Result<Effect, DomainError> {
    let hash = ctx.request_hash.clone().unwrap();
    let hash = hash.as_str();
    let task_effect = |task: shepherd_core::model::Task| Effect::Task(task.id);
    Ok(match call.clone() {
        Call::CreateTask {
            epic,
            planning_required,
            plan_review,
            work_review,
        } => {
            let input = TaskCreate {
                title: "Generated".into(),
                type_key: "code".into(),
                planning_required: Some(planning_required),
                plan_review: Some(plan_review),
                work_review: Some(work_review),
                ..Default::default()
            };
            task_effect(store.create_task(ctx, project, epic, input).await?.value)
        }
        Call::AcceptTask(task) => task_effect(store.accept_task(ctx, project, task).await?.value),
        Call::CreateDependency(input) => {
            Effect::Dependency(store.create_dependency(ctx, project, input).await?.value.id)
        }
        Call::DeleteDependency(id) => {
            store.delete_dependency(ctx, project, id).await?;
            Effect::Dependency(id)
        }
        Call::Claim {
            task,
            phase,
            submission,
        } => {
            let input = ClaimInput {
                phase,
                submission_id: submission,
                ttl_seconds: None,
            };
            let grant = store
                .claim_task(ctx, project, task, input, hash)
                .await?
                .into_inner();
            Effect::Lease {
                claim: grant.claim.id,
                token: grant.lease_token,
            }
        }
        Call::Renew { claim, token } => {
            let renewed = store
                .renew_claim(
                    ctx,
                    project,
                    claim,
                    &token,
                    RenewInput { ttl_seconds: None },
                    hash,
                )
                .await?;
            Effect::Resource(renewed.into_inner().id.to_string())
        }
        Call::Release { claim, token } => {
            let released = store
                .release_claim(ctx, project, claim, &token, hash)
                .await?;
            Effect::Resource(released.into_inner().id.to_string())
        }
        Call::CreateDocument { task, kind } => {
            let input = DocumentCreate {
                owner: DocumentOwner::Task(task),
                kind,
                title: format!("{} output", kind.as_str()),
                body: format!("{} body", kind.as_str()),
                links: Vec::new(),
            };
            let document = store
                .create_document(ctx, project, input, hash)
                .await?
                .into_inner();
            Effect::Revision(document.latest_revision_id.as_uuid())
        }
        Call::SelectPlan { task, revision } => {
            let input = SelectPlanInput {
                document_revision_id: revision,
            };
            task_effect(
                store
                    .select_task_plan(ctx, project, task, input)
                    .await?
                    .value,
            )
        }
        Call::Report {
            claim,
            token,
            succeeded,
            revisions,
        } => {
            let input = ReportInput {
                outcome: if succeeded {
                    SessionOutcome::Succeeded
                } else {
                    SessionOutcome::Failed
                },
                summary: "generated".into(),
                failure_reason: if succeeded {
                    String::new()
                } else {
                    "step failed".into()
                },
                pull_request_url: None,
                client: None,
                client_session_id: None,
                learnings: None,
                document_revision_ids: revisions,
                links: serde_json::json!([]),
            };
            let session = store
                .report_claim(ctx, project, claim, &token, input, hash)
                .await?;
            Effect::Resource(session.into_inner().id.to_string())
        }
        Call::Review {
            submission,
            approve,
            lease,
        } => {
            let input = ReviewInput {
                decision: if approve {
                    ReviewDecision::Approve
                } else {
                    ReviewDecision::Reject
                },
                reason: "generated review".into(),
                claim_id: lease.as_ref().map(|(claim, _)| *claim),
            };
            let token = lease.as_ref().map(|(_, token)| token.as_str());
            let review = store
                .review_submission(ctx, project, submission, token, input, hash)
                .await?;
            Effect::Resource(review.into_inner().id.to_string())
        }
        Call::Withdraw(submission) => {
            let withdrawn = store
                .withdraw_submission(ctx, project, submission, reason(), hash)
                .await?;
            Effect::Resource(withdrawn.into_inner().id.to_string())
        }
        Call::BlockTask(task) => {
            task_effect(store.block_task(ctx, project, task, reason()).await?.value)
        }
        Call::UnblockTask(task) => task_effect(store.unblock_task(ctx, project, task).await?.value),
        Call::CancelTask(task) => {
            task_effect(store.cancel_task(ctx, project, task, reason()).await?.value)
        }
        Call::WaiveTask(task) => {
            task_effect(store.waive_task(ctx, project, task, reason()).await?.value)
        }
        Call::ArchiveTask(task) => task_effect(
            store
                .archive_task(ctx, project, task, reason())
                .await?
                .value,
        ),
        Call::BlockEpic(epic) => {
            let epic = store.block_epic(ctx, project, epic, reason()).await?.value;
            Effect::Resource(epic.id.to_string())
        }
        Call::UnblockEpic(epic) => Effect::Resource(
            store
                .unblock_epic(ctx, project, epic)
                .await?
                .value
                .id
                .to_string(),
        ),
        Call::CancelEpic(epic) => {
            let epic = store.cancel_epic(ctx, project, epic, reason()).await?.value;
            Effect::Resource(epic.id.to_string())
        }
        Call::CompleteEpic(epic) => {
            let epic = store
                .complete_epic(ctx, project, epic, reason())
                .await?
                .value;
            Effect::Resource(epic.id.to_string())
        }
    })
}

impl Call {
    pub fn label(&self) -> &'static str {
        match self {
            Call::CreateTask { .. } => "createTask",
            Call::AcceptTask(_) => "acceptTask",
            Call::CreateDependency(_) => "createDependency",
            Call::DeleteDependency(_) => "deleteDependency",
            Call::Claim { .. } => "claimTask",
            Call::Renew { .. } => "renewClaim",
            Call::Release { .. } => "releaseClaim",
            Call::CreateDocument { .. } => "createDocument",
            Call::SelectPlan { .. } => "selectTaskPlan",
            Call::Report { .. } => "reportClaim",
            Call::Review { .. } => "reviewSubmission",
            Call::Withdraw(_) => "withdrawSubmission",
            Call::BlockTask(_) => "blockTask",
            Call::UnblockTask(_) => "unblockTask",
            Call::CancelTask(_) => "cancelTask",
            Call::WaiveTask(_) => "waiveTask",
            Call::ArchiveTask(_) => "archiveTask",
            Call::BlockEpic(_) => "blockEpic",
            Call::UnblockEpic(_) => "unblockEpic",
            Call::CancelEpic(_) => "cancelEpic",
            Call::CompleteEpic(_) => "completeEpic",
        }
    }
}
