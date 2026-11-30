use serde_json::Value;
use shepherd_client::{Client, ListGoalsQuery, ListProjectsQuery};

use super::json;
use crate::args::Args;
use crate::catalog::ProjectTool;
use crate::result::Failure;

pub async fn call(op: ProjectTool, client: &Client, args: &Args<'_>) -> Result<Value, Failure> {
    Ok(match op {
        ProjectTool::ListProjects => {
            let query = ListProjectsQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                include_archived: args.opt("include_archived")?,
            };
            json(client.list_projects(&query).await?)
        }
        ProjectTool::GetProject => json(client.get_project(args.get("project_id")?).await?),
        ProjectTool::ListGoals => {
            let query = ListGoalsQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                include_archived: args.opt("include_archived")?,
            };
            json(client.list_goals(args.get("project_id")?, &query).await?)
        }
        ProjectTool::GetGoal => json(
            client
                .get_goal(args.get("project_id")?, args.get("goal_id")?)
                .await?,
        ),
        ProjectTool::GetGoalGraph => json(
            client
                .get_goal_graph(args.get("project_id")?, args.get("goal_id")?)
                .await?,
        ),
    })
}
