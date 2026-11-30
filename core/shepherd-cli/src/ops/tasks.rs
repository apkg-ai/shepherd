use clap::Subcommand;
use shepherd_client::ListTasksQuery;
use shepherd_client::types::{EntityStatus, TaskPhase};
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Page, wire};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum TaskOps {
    /// List a project's tasks.
    #[command(name = "listTasks")]
    ListTasks {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        epic_id: Option<Uuid>,
        #[arg(long, value_parser = wire::<EntityStatus>)]
        status: Option<EntityStatus>,
        #[arg(long, value_parser = wire::<TaskPhase>)]
        phase: Option<TaskPhase>,
        #[arg(long)]
        type_key: Option<String>,
        #[arg(long)]
        include_archived: Option<bool>,
    },
    /// Create a task in an epic.
    #[command(name = "createTask")]
    CreateTask {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Show a task with its eligibility.
    #[command(name = "getTask")]
    GetTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
    },
    /// Edit a task's text, type or policies.
    #[command(name = "updateTask")]
    UpdateTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Archive a task.
    #[command(name = "archiveTask")]
    ArchiveTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Accept a proposed task.
    #[command(name = "acceptTask")]
    AcceptTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Block a task with a reason; active claims are revoked.
    #[command(name = "blockTask")]
    BlockTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Clear a task's block.
    #[command(name = "unblockTask")]
    UnblockTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Cancel a task.
    #[command(name = "cancelTask")]
    CancelTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Waive a task so it no longer gates its epic.
    #[command(name = "waiveTask")]
    WaiveTask {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
}

impl TaskOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListTasks {
                project_id,
                page,
                epic_id,
                status,
                phase,
                type_key,
                include_archived,
            } => Reply::of(
                client
                    .list_tasks(
                        project_id,
                        &ListTasksQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            epic_id,
                            status,
                            phase,
                            type_key,
                            include_archived,
                        },
                    )
                    .await?,
            ),
            Self::CreateTask {
                project_id,
                body,
                keyed,
            } => Reply::of(
                client
                    .create_task(project_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
            Self::GetTask {
                project_id,
                task_id,
            } => Reply::of(client.get_task(project_id, task_id).await?),
            Self::UpdateTask {
                project_id,
                task_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .update_task(project_id, task_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::ArchiveTask {
                project_id,
                task_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .archive_task(project_id, task_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::AcceptTask {
                project_id,
                task_id,
                guarded,
            } => Reply::of(
                client
                    .accept_task(project_id, task_id, &guarded.opts())
                    .await?,
            ),
            Self::BlockTask {
                project_id,
                task_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .block_task(project_id, task_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::UnblockTask {
                project_id,
                task_id,
                guarded,
            } => Reply::of(
                client
                    .unblock_task(project_id, task_id, &guarded.opts())
                    .await?,
            ),
            Self::CancelTask {
                project_id,
                task_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .cancel_task(project_id, task_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::WaiveTask {
                project_id,
                task_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .waive_task(project_id, task_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
        }
    }
}
