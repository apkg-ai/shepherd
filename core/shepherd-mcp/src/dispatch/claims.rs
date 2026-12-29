use serde_json::{Value, json};
use shepherd_client::types::{ClaimGrant, ClaimInput, RenewInput, ReportInput};
use shepherd_client::{Client, ListClaimsQuery, ListWorkQuery};
use uuid::Uuid;

use super::json;
use crate::args::Args;
use crate::catalog::ClaimTool;
use crate::leases::Leases;
use crate::result::Failure;

pub async fn call(
    op: ClaimTool,
    client: &Client,
    leases: &Leases,
    args: &Args<'_>,
) -> Result<Value, Failure> {
    let project_id: Uuid = args.get("project_id")?;
    Ok(match op {
        ClaimTool::ListWork => {
            let query = ListWorkQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                epic_id: args.opt("epic_id")?,
                type_key: args.opt("type_key")?,
            };
            json(
                client
                    .list_work(project_id, args.get("phase")?, &query)
                    .await?,
            )
        }
        ClaimTool::GetTaskContext => json(
            client
                .get_task_context(project_id, args.get("task_id")?)
                .await?,
        ),
        ClaimTool::ClaimTask => {
            let body: ClaimInput = args.body()?;
            let task_id = args.get("task_id")?;
            let ClaimGrant {
                claim,
                context,
                lease_token,
            } = client
                .claim_task(project_id, task_id, &body, &args.guarded()?)
                .await?;
            leases.hold(project_id, claim.id, lease_token);
            json!({ "claim": claim, "context": context })
        }
        ClaimTool::ListClaims => {
            let query = ListClaimsQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                task_id: args.opt("task_id")?,
                active: args.opt("active")?,
            };
            json(client.list_claims(project_id, &query).await?)
        }
        ClaimTool::RenewClaim => {
            let body: RenewInput = args.body()?;
            let claim_id = args.get("claim_id")?;
            let opts = args
                .keyed()?
                .lease_token(leases.lease(project_id, claim_id)?);
            json(
                client
                    .renew_claim(project_id, claim_id, &body, &opts)
                    .await?,
            )
        }
        ClaimTool::ReleaseClaim => {
            let claim_id = args.get("claim_id")?;
            let opts = args
                .keyed()?
                .lease_token(leases.lease(project_id, claim_id)?);
            json(client.release_claim(project_id, claim_id, &opts).await?)
        }
        ClaimTool::ReportClaim => {
            let body: ReportInput = args.body()?;
            let claim_id = args.get("claim_id")?;
            let opts = args
                .keyed()?
                .lease_token(leases.lease(project_id, claim_id)?);
            json(
                client
                    .report_claim(project_id, claim_id, &body, &opts)
                    .await?,
            )
        }
        ClaimTool::ListTaskSessions => json(
            client
                .list_task_sessions(project_id, args.get("task_id")?, &args.page()?)
                .await?,
        ),
        ClaimTool::ListEpicLearnings => json(
            client
                .list_epic_learnings(project_id, args.get("epic_id")?, &args.page()?)
                .await?,
        ),
    })
}
