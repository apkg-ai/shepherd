use std::path::{Path, PathBuf};

use clap::Subcommand;
use serde_json::json;
use shepherd_client::types::{ClaimInput, ClaimInputPhase};
use shepherd_client::{CallOptions, ListClaimsQuery, ListWorkQuery, PageQuery};
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Leased, Page, wire};
use crate::context::{Context, Reply};
use crate::exit::Failure;
use crate::secrets::{Reserved, lease_record};

#[derive(Subcommand, Debug)]
pub enum ClaimOps {
    /// List tasks the caller may claim in one phase now.
    #[command(name = "listWork")]
    ListWork {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long, value_parser = wire::<ClaimInputPhase>)]
        phase: ClaimInputPhase,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        epic_id: Option<Uuid>,
        #[arg(long)]
        type_key: Option<String>,
    },
    /// Show what a worker needs: task, plan, documents and history pointers.
    #[command(name = "getTaskContext")]
    GetTaskContext {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
    },
    /// Claim a task for one phase; the lease goes to --save-lease, never to stdout.
    #[command(name = "claimTask")]
    ClaimTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
        /// New file (0600) for the lease that renew, release and report need.
        #[arg(long)]
        save_lease: PathBuf,
    },
    /// List a project's claims.
    #[command(name = "listClaims")]
    ListClaims {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        task_id: Option<Uuid>,
        #[arg(long)]
        active: Option<bool>,
    },
    /// Extend a held lease.
    #[command(name = "renewClaim")]
    RenewClaim {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        claim_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
        #[command(flatten)]
        leased: Leased,
    },
    /// Give a claim back without reporting.
    #[command(name = "releaseClaim")]
    ReleaseClaim {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        claim_id: Uuid,
        #[command(flatten)]
        keyed: Keyed,
        #[command(flatten)]
        leased: Leased,
    },
    /// Report a claim's outcome; this ends the claim.
    #[command(name = "reportClaim")]
    ReportClaim {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        claim_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
        #[command(flatten)]
        leased: Leased,
    },
    /// List a task's work sessions.
    #[command(name = "listTaskSessions")]
    ListTaskSessions {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        page: Page,
    },
    /// List an epic's accepted learnings.
    #[command(name = "listEpicLearnings")]
    ListEpicLearnings {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        page: Page,
    },
}

impl ClaimOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListWork {
                project_id,
                phase,
                page,
                epic_id,
                type_key,
            } => Reply::of(
                client
                    .list_work(
                        project_id,
                        phase,
                        &ListWorkQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            epic_id,
                            type_key,
                        },
                    )
                    .await?,
            ),
            Self::GetTaskContext {
                project_id,
                task_id,
            } => Reply::of(client.get_task_context(project_id, task_id).await?),
            Self::ClaimTask {
                project_id,
                task_id,
                body,
                guarded,
                save_lease,
            } => {
                let input = body.read()?;
                claim_task(
                    cx,
                    project_id,
                    task_id,
                    &input,
                    &guarded.opts(),
                    &save_lease,
                )
                .await
            }
            Self::ListClaims {
                project_id,
                page,
                task_id,
                active,
            } => Reply::of(
                client
                    .list_claims(
                        project_id,
                        &ListClaimsQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            task_id,
                            active,
                        },
                    )
                    .await?,
            ),
            Self::RenewClaim {
                project_id,
                claim_id,
                body,
                keyed,
                leased,
            } => Reply::of(
                client
                    .renew_claim(
                        project_id,
                        claim_id,
                        &body.read()?,
                        &leased.apply(keyed.opts())?,
                    )
                    .await?,
            ),
            Self::ReleaseClaim {
                project_id,
                claim_id,
                keyed,
                leased,
            } => Reply::of(
                client
                    .release_claim(project_id, claim_id, &leased.apply(keyed.opts())?)
                    .await?,
            ),
            Self::ReportClaim {
                project_id,
                claim_id,
                body,
                keyed,
                leased,
            } => Reply::of(
                client
                    .report_claim(
                        project_id,
                        claim_id,
                        &body.read()?,
                        &leased.apply(keyed.opts())?,
                    )
                    .await?,
            ),
            Self::ListTaskSessions {
                project_id,
                task_id,
                page,
            } => Reply::of(
                client
                    .list_task_sessions(
                        project_id,
                        task_id,
                        &PageQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                        },
                    )
                    .await?,
            ),
            Self::ListEpicLearnings {
                project_id,
                epic_id,
                page,
            } => Reply::of(
                client
                    .list_epic_learnings(
                        project_id,
                        epic_id,
                        &PageQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                        },
                    )
                    .await?,
            ),
        }
    }
}

/// Reserves the lease file first, so an existing path fails before the task is claimed.
pub async fn claim_task(
    cx: &Context,
    project_id: Uuid,
    task_id: Uuid,
    input: &ClaimInput,
    opts: &CallOptions,
    save_lease: &Path,
) -> Result<Reply, Failure> {
    let lease_file = Reserved::create(save_lease)?;
    let grant = cx
        .client
        .claim_task(project_id, task_id, input, opts)
        .await?;
    lease_file
        .fill(&lease_record(project_id, &grant))
        .map_err(|detail| {
            let expires_at = json!(grant.claim.expires_at);
            Failure::Unsaved(format!(
                "claim {} was granted, but saving its lease failed: {detail}. Without the lease the claim cannot be renewed, released or reported; it lapses at {}.",
                grant.claim.id,
                expires_at.as_str().unwrap_or_default()
            ))
        })?;
    Reply::of(json!({ "claim": grant.claim, "context": grant.context }))
}
