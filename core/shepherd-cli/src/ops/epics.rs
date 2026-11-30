use clap::Subcommand;
use shepherd_client::ListEpicsQuery;
use shepherd_client::types::EntityStatus;
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Page, wire};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum EpicOps {
    /// List a project's epics.
    #[command(name = "listEpics")]
    ListEpics {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        goal_id: Option<Uuid>,
        #[arg(long, value_parser = wire::<EntityStatus>)]
        status: Option<EntityStatus>,
        #[arg(long)]
        include_archived: Option<bool>,
    },
    /// Create an epic in a goal.
    #[command(name = "createEpic")]
    CreateEpic {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Show an epic.
    #[command(name = "getEpic")]
    GetEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
    },
    /// Edit an epic's title or description.
    #[command(name = "updateEpic")]
    UpdateEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Archive an epic.
    #[command(name = "archiveEpic")]
    ArchiveEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Accept a proposed epic.
    #[command(name = "acceptEpic")]
    AcceptEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Block an epic with a reason.
    #[command(name = "blockEpic")]
    BlockEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Clear an epic's block.
    #[command(name = "unblockEpic")]
    UnblockEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Cancel an epic.
    #[command(name = "cancelEpic")]
    CancelEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Complete an epic whose remaining tasks are waived.
    #[command(name = "completeEpic")]
    CompleteEpic {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Show an epic's task dependency graph.
    #[command(name = "getEpicGraph")]
    GetEpicGraph {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        epic_id: Uuid,
    },
}

impl EpicOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListEpics {
                project_id,
                page,
                goal_id,
                status,
                include_archived,
            } => Reply::of(
                client
                    .list_epics(
                        project_id,
                        &ListEpicsQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            goal_id,
                            status,
                            include_archived,
                        },
                    )
                    .await?,
            ),
            Self::CreateEpic {
                project_id,
                body,
                keyed,
            } => Reply::of(
                client
                    .create_epic(project_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
            Self::GetEpic {
                project_id,
                epic_id,
            } => Reply::of(client.get_epic(project_id, epic_id).await?),
            Self::UpdateEpic {
                project_id,
                epic_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .update_epic(project_id, epic_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::ArchiveEpic {
                project_id,
                epic_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .archive_epic(project_id, epic_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::AcceptEpic {
                project_id,
                epic_id,
                guarded,
            } => Reply::of(
                client
                    .accept_epic(project_id, epic_id, &guarded.opts())
                    .await?,
            ),
            Self::BlockEpic {
                project_id,
                epic_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .block_epic(project_id, epic_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::UnblockEpic {
                project_id,
                epic_id,
                guarded,
            } => Reply::of(
                client
                    .unblock_epic(project_id, epic_id, &guarded.opts())
                    .await?,
            ),
            Self::CancelEpic {
                project_id,
                epic_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .cancel_epic(project_id, epic_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::CompleteEpic {
                project_id,
                epic_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .complete_epic(project_id, epic_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::GetEpicGraph {
                project_id,
                epic_id,
            } => Reply::of(client.get_epic_graph(project_id, epic_id).await?),
        }
    }
}
