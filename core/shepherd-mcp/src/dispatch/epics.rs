use serde_json::Value;
use shepherd_client::types::{EpicCreate, ReasonInput, TextPatch};
use shepherd_client::{Client, ListEpicsQuery};

use super::json;
use crate::args::Args;
use crate::catalog::EpicTool;
use crate::result::Failure;

pub async fn call(op: EpicTool, client: &Client, args: &Args<'_>) -> Result<Value, Failure> {
    let project_id = args.get("project_id")?;
    Ok(match op {
        EpicTool::ListEpics => {
            let query = ListEpicsQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                goal_id: args.opt("goal_id")?,
                status: args.opt("status")?,
                include_archived: args.opt("include_archived")?,
            };
            json(client.list_epics(project_id, &query).await?)
        }
        EpicTool::CreateEpic => {
            let body: EpicCreate = args.body()?;
            json(
                client
                    .create_epic(project_id, &body, &args.keyed()?)
                    .await?,
            )
        }
        EpicTool::GetEpic => json(client.get_epic(project_id, args.get("epic_id")?).await?),
        EpicTool::UpdateEpic => {
            let body: TextPatch = args.body()?;
            let epic_id = args.get("epic_id")?;
            json(
                client
                    .update_epic(project_id, epic_id, &body, &args.guarded()?)
                    .await?,
            )
        }
        EpicTool::BlockEpic => {
            let body: ReasonInput = args.body()?;
            let epic_id = args.get("epic_id")?;
            json(
                client
                    .block_epic(project_id, epic_id, &body, &args.guarded()?)
                    .await?,
            )
        }
        EpicTool::GetEpicGraph => json(
            client
                .get_epic_graph(project_id, args.get("epic_id")?)
                .await?,
        ),
    })
}
