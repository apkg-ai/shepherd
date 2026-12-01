use serde_json::Value;
use shepherd_client::types::DependencyCreate;
use shepherd_client::{Client, ListDependenciesQuery};

use super::json;
use crate::args::Args;
use crate::catalog::DependencyTool;
use crate::result::Failure;

pub async fn call(op: DependencyTool, client: &Client, args: &Args<'_>) -> Result<Value, Failure> {
    let project_id = args.get("project_id")?;
    Ok(match op {
        DependencyTool::ListDependencies => {
            let query = ListDependenciesQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                level: args.opt("level")?,
                scope_id: args.opt("scope_id")?,
            };
            json(client.list_dependencies(project_id, &query).await?)
        }
        DependencyTool::CreateDependency => {
            let body: DependencyCreate = args.body()?;
            json(
                client
                    .create_dependency(project_id, &body, &args.keyed()?)
                    .await?,
            )
        }
    })
}
