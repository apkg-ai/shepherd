use serde_json::Value;
use shepherd_client::types::{ReasonInput, TaskCreate, TaskPatch};
use shepherd_client::{Client, ListTaskTypesQuery, ListTasksQuery};

use super::json;
use crate::args::Args;
use crate::catalog::TaskTool;
use crate::result::Failure;

pub async fn call(op: TaskTool, client: &Client, args: &Args<'_>) -> Result<Value, Failure> {
    let project_id = args.get("project_id")?;
    Ok(match op {
        TaskTool::ListTasks => {
            let query = ListTasksQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                epic_id: args.opt("epic_id")?,
                status: args.opt("status")?,
                phase: args.opt("phase")?,
                type_key: args.opt("type_key")?,
                include_archived: args.opt("include_archived")?,
            };
            json(client.list_tasks(project_id, &query).await?)
        }
        TaskTool::CreateTask => {
            let body: TaskCreate = args.body()?;
            json(
                client
                    .create_task(project_id, &body, &args.keyed()?)
                    .await?,
            )
        }
        TaskTool::GetTask => json(client.get_task(project_id, args.get("task_id")?).await?),
        TaskTool::UpdateTask => {
            let body: TaskPatch = args.body()?;
            let task_id = args.get("task_id")?;
            json(
                client
                    .update_task(project_id, task_id, &body, &args.guarded()?)
                    .await?,
            )
        }
        TaskTool::BlockTask => {
            let body: ReasonInput = args.body()?;
            let task_id = args.get("task_id")?;
            json(
                client
                    .block_task(project_id, task_id, &body, &args.guarded()?)
                    .await?,
            )
        }
        TaskTool::ListTaskTypes => {
            let query = ListTaskTypesQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                include_archived: args.opt("include_archived")?,
            };
            json(client.list_task_types(project_id, &query).await?)
        }
    })
}
