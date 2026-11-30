use serde_json::Value;
use shepherd_client::types::{ReasonInput, ReviewInput};
use shepherd_client::{Client, ListSubmissionsQuery};

use super::json;
use crate::args::Args;
use crate::catalog::ReviewTool;
use crate::leases::Leases;
use crate::result::Failure;

pub async fn call(
    op: ReviewTool,
    client: &Client,
    leases: &Leases,
    args: &Args<'_>,
) -> Result<Value, Failure> {
    let project_id = args.get("project_id")?;
    Ok(match op {
        ReviewTool::ListSubmissions => {
            let query = ListSubmissionsQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                task_id: args.opt("task_id")?,
                status: args.opt("status")?,
                kind: args.opt("kind")?,
                policy: args.opt("policy")?,
            };
            json(client.list_submissions(project_id, &query).await?)
        }
        ReviewTool::GetSubmission => json(
            client
                .get_submission(project_id, args.get("submission_id")?)
                .await?,
        ),
        ReviewTool::WithdrawSubmission => {
            let body: ReasonInput = args.body()?;
            let submission_id = args.get("submission_id")?;
            json(
                client
                    .withdraw_submission(project_id, submission_id, &body, &args.guarded()?)
                    .await?,
            )
        }
        ReviewTool::ReviewSubmission => {
            let body: ReviewInput = args.body()?;
            let submission_id = args.get("submission_id")?;
            let lease = leases.lease(project_id, args.get("claim_id")?)?;
            let opts = args.guarded()?.lease_token(lease);
            json(
                client
                    .review_submission(project_id, submission_id, &body, &opts)
                    .await?,
            )
        }
        ReviewTool::ListSubmissionReviews => json(
            client
                .list_submission_reviews(project_id, args.get("submission_id")?, &args.page()?)
                .await?,
        ),
    })
}
