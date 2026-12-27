//! Shorthands for the agent work loop; each calls the same typed client method as its `api` form.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use shepherd_client::CallOptions;
use shepherd_client::types::{ClaimInput, ClaimInputPhase, RenewInput};
use uuid::Uuid;

use crate::context::{Context, Reply};
use crate::exit::Failure;
use crate::ops::args::{Body, Guarded, Keyed, Leased, Page, wire};
use crate::ops::claims::{ClaimOps, claim_task};
use crate::ops::documents::DocumentOps;
use crate::ops::reviews::ReviewOps;
use crate::ops::tasks::TaskOps;
use crate::secrets::{Lease, read_lease};

#[derive(Subcommand, Debug)]
pub enum Work {
    /// List tasks the caller may claim in one phase now (listWork).
    List {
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
}

#[derive(Subcommand, Debug)]
pub enum Task {
    /// Show a task with its eligibility (getTask).
    Get {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
    },
    /// Show what a worker needs without claiming anything (getTaskContext).
    Context {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
    },
    /// Claim a task for one phase; the lease goes to --save-lease (claimTask).
    Claim {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[arg(long, value_parser = wire::<ClaimInputPhase>)]
        phase: ClaimInputPhase,
        /// Lease length in seconds; renew every third of it while working.
        #[arg(long, default_value_t = 300)]
        ttl: i32,
        /// Submission to review, for --phase review.
        #[arg(long)]
        submission_id: Option<Uuid>,
        #[command(flatten)]
        guarded: Guarded,
        /// New file (0600) for the lease that the claim commands need.
        #[arg(long)]
        save_lease: PathBuf,
    },
}

/// The lease file names the project and claim, so claim commands need no ids.
#[derive(Args, Debug)]
pub struct HeldLease {
    /// Lease file written by `task claim --save-lease`.
    #[arg(long)]
    lease_file: PathBuf,
}

impl HeldLease {
    /// The claim's project and claim ids, and call options carrying its lease token.
    fn read(&self, keyed: &Keyed) -> Result<(Uuid, Uuid, CallOptions), Failure> {
        let Lease {
            project_id,
            claim_id,
            lease_token,
        } = read_lease(&self.lease_file)?;
        let opts = CallOptions {
            lease_token: Some(lease_token),
            ..keyed.opts()
        };
        Ok((project_id, claim_id, opts))
    }
}

#[derive(Subcommand, Debug)]
pub enum Claim {
    /// Extend the lease (renewClaim).
    Renew {
        #[command(flatten)]
        lease: HeldLease,
        /// Lease length in seconds; omitted, the claim keeps its current length.
        #[arg(long)]
        ttl: Option<i32>,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Give the claim back without reporting (releaseClaim).
    Release {
        #[command(flatten)]
        lease: HeldLease,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Report the claim's outcome; this ends the claim (reportClaim).
    Report {
        #[command(flatten)]
        lease: HeldLease,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
}

#[derive(Subcommand, Debug)]
pub enum Document {
    /// Append a revision to a document (createDocumentRevision).
    Append {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        document_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
}

#[derive(Subcommand, Debug)]
pub enum Submission {
    /// Approve or reject a submission; agent reviewers pass their lease (reviewSubmission).
    Review {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        submission_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
        #[command(flatten)]
        leased: Leased,
    },
}

impl Work {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let Self::List {
            project_id,
            phase,
            page,
            epic_id,
            type_key,
        } = self;
        ClaimOps::ListWork {
            project_id,
            phase,
            page,
            epic_id,
            type_key,
        }
        .run(cx)
        .await
    }
}

impl Task {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        match self {
            Self::Get {
                project_id,
                task_id,
            } => {
                TaskOps::GetTask {
                    project_id,
                    task_id,
                }
                .run(cx)
                .await
            }
            Self::Context {
                project_id,
                task_id,
            } => {
                ClaimOps::GetTaskContext {
                    project_id,
                    task_id,
                }
                .run(cx)
                .await
            }
            Self::Claim {
                project_id,
                task_id,
                phase,
                ttl,
                submission_id,
                guarded,
                save_lease,
            } => {
                let input = ClaimInput {
                    phase,
                    submission_id,
                    ttl_seconds: Some(ttl),
                };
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
        }
    }
}

impl Claim {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::Renew { lease, ttl, keyed } => {
                let (project_id, claim_id, opts) = lease.read(&keyed)?;
                let input = RenewInput { ttl_seconds: ttl };
                Reply::of(
                    client
                        .renew_claim(project_id, claim_id, &input, &opts)
                        .await?,
                )
            }
            Self::Release { lease, keyed } => {
                let (project_id, claim_id, opts) = lease.read(&keyed)?;
                Reply::of(client.release_claim(project_id, claim_id, &opts).await?)
            }
            Self::Report { lease, body, keyed } => {
                let (project_id, claim_id, opts) = lease.read(&keyed)?;
                let input = body.read()?;
                Reply::of(
                    client
                        .report_claim(project_id, claim_id, &input, &opts)
                        .await?,
                )
            }
        }
    }
}

impl Document {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let Self::Append {
            project_id,
            document_id,
            body,
            guarded,
        } = self;
        DocumentOps::CreateDocumentRevision {
            project_id,
            document_id,
            body,
            guarded,
        }
        .run(cx)
        .await
    }
}

impl Submission {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let Self::Review {
            project_id,
            submission_id,
            body,
            guarded,
            leased,
        } = self;
        ReviewOps::ReviewSubmission {
            project_id,
            submission_id,
            body,
            guarded,
            leased,
        }
        .run(cx)
        .await
    }
}
