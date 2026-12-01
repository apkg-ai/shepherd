use serde_json::Value;
use shepherd_client::{Client, ListHistoryQuery};

use super::json;
use crate::args::Args;
use crate::catalog::HistoryTool;
use crate::result::Failure;

pub async fn call(op: HistoryTool, client: &Client, args: &Args<'_>) -> Result<Value, Failure> {
    let project_id = args.get("project_id")?;
    Ok(match op {
        HistoryTool::ListHistory => {
            let query = ListHistoryQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                resource_id: args.opt("resource_id")?,
            };
            json(client.list_history(project_id, &query).await?)
        }
    })
}
