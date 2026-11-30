use clap::Subcommand;
use shepherd_client::ListTaskTypesQuery;
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Page};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum TaskTypeOps {
    /// List a project's task types.
    #[command(name = "listTaskTypes")]
    ListTaskTypes {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        include_archived: Option<bool>,
    },
    /// Add a custom task type.
    #[command(name = "createTaskType")]
    CreateTaskType {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Edit or archive a task type.
    #[command(name = "updateTaskType")]
    UpdateTaskType {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        type_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
}

impl TaskTypeOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListTaskTypes {
                project_id,
                page,
                include_archived,
            } => Reply::of(
                client
                    .list_task_types(
                        project_id,
                        &ListTaskTypesQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            include_archived,
                        },
                    )
                    .await?,
            ),
            Self::CreateTaskType {
                project_id,
                body,
                keyed,
            } => Reply::of(
                client
                    .create_task_type(project_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
            Self::UpdateTaskType {
                project_id,
                type_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .update_task_type(project_id, type_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
        }
    }
}
