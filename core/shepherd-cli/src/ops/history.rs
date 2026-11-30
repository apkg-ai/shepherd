use clap::Subcommand;
use shepherd_client::ListHistoryQuery;
use uuid::Uuid;

use super::args::Page;
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum HistoryOps {
    /// List a project's audit events, newest first.
    #[command(name = "listHistory")]
    ListHistory {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        resource_id: Option<Uuid>,
    },
    /// Stream a project's events as one JSON object per line.
    #[command(name = "getEvents")]
    GetEvents {
        #[arg(long)]
        project_id: Uuid,
        /// Event id to resume after; without it the stream starts at the current end.
        #[arg(long)]
        after: Option<String>,
    },
}

impl HistoryOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        match self {
            Self::ListHistory {
                project_id,
                page,
                resource_id,
            } => Reply::of(
                cx.client
                    .list_history(
                        project_id,
                        &ListHistoryQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            resource_id,
                        },
                    )
                    .await?,
            ),
            Self::GetEvents { project_id, after } => {
                if cx.has_output() {
                    return Err(Failure::Usage(
                        "getEvents streams to stdout; redirect it instead of --output".into(),
                    ));
                }
                let stream = cx.client.get_events(project_id, after).await?;
                Ok(Reply::Events(Box::new(stream)))
            }
        }
    }
}
