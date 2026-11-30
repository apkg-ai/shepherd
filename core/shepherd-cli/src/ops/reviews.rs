use clap::Subcommand;
use shepherd_client::types::{ReviewPolicy, SubmissionKind, SubmissionStatus};
use shepherd_client::{ListSubmissionsQuery, PageQuery};
use uuid::Uuid;

use super::args::{Body, Guarded, Leased, Page, wire};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum ReviewOps {
    /// List submissions awaiting or past review.
    #[command(name = "listSubmissions")]
    ListSubmissions {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        task_id: Option<Uuid>,
        #[arg(long, value_parser = wire::<SubmissionStatus>)]
        status: Option<SubmissionStatus>,
        #[arg(long, value_parser = wire::<SubmissionKind>)]
        kind: Option<SubmissionKind>,
        #[arg(long, value_parser = wire::<ReviewPolicy>)]
        policy: Option<ReviewPolicy>,
    },
    /// Show a submission.
    #[command(name = "getSubmission")]
    GetSubmission {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        submission_id: Uuid,
    },
    /// Withdraw a pending submission.
    #[command(name = "withdrawSubmission")]
    WithdrawSubmission {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        submission_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Approve or reject a submission; agent reviewers pass their review-phase lease.
    #[command(name = "reviewSubmission")]
    ReviewSubmission {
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
    /// List the reviews of a submission.
    #[command(name = "listSubmissionReviews")]
    ListSubmissionReviews {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        submission_id: Uuid,
        #[command(flatten)]
        page: Page,
    },
}

impl ReviewOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListSubmissions {
                project_id,
                page,
                task_id,
                status,
                kind,
                policy,
            } => Reply::of(
                client
                    .list_submissions(
                        project_id,
                        &ListSubmissionsQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            task_id,
                            status,
                            kind,
                            policy,
                        },
                    )
                    .await?,
            ),
            Self::GetSubmission {
                project_id,
                submission_id,
            } => Reply::of(client.get_submission(project_id, submission_id).await?),
            Self::WithdrawSubmission {
                project_id,
                submission_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .withdraw_submission(project_id, submission_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::ReviewSubmission {
                project_id,
                submission_id,
                body,
                guarded,
                leased,
            } => Reply::of(
                client
                    .review_submission(
                        project_id,
                        submission_id,
                        &body.read()?,
                        &leased.apply(guarded.opts())?,
                    )
                    .await?,
            ),
            Self::ListSubmissionReviews {
                project_id,
                submission_id,
                page,
            } => Reply::of(
                client
                    .list_submission_reviews(
                        project_id,
                        submission_id,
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
