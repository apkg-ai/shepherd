use clap::Subcommand;
use serde_json::json;
use shepherd_client::PageQuery;
use shepherd_client::types::BrowserSession;
use uuid::Uuid;

use super::args::{Body, Keyed, Page};
use crate::context::{Context, Reply};
use crate::exit::Failure;
use crate::secrets::Reserved;

#[derive(Subcommand, Debug)]
pub enum IdentityOps {
    /// Report daemon health.
    #[command(name = "getHealth")]
    GetHealth,
    /// Show the actor the token authenticates as.
    #[command(name = "getPrincipal")]
    GetPrincipal,
    /// Exchange the owner token for a browser session; the CSRF token goes to --output.
    #[command(name = "createBrowserSession")]
    CreateBrowserSession {
        #[command(flatten)]
        body: Body,
    },
    /// Show the browser session; the CSRF token goes to --output.
    #[command(name = "getBrowserSession")]
    GetBrowserSession,
    /// End the browser session.
    #[command(name = "deleteBrowserSession")]
    DeleteBrowserSession,
    /// List registered agents.
    #[command(name = "listAgents")]
    ListAgents {
        #[command(flatten)]
        page: Page,
    },
    /// Register an agent; its token goes to --output, ready for --token-file.
    #[command(name = "createAgent")]
    CreateAgent {
        #[command(flatten)]
        body: Body,
    },
    /// Revoke an agent's credential.
    #[command(name = "revokeAgent")]
    RevokeAgent {
        #[arg(long)]
        agent_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
}

impl IdentityOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        match self {
            Self::GetHealth => Reply::of(cx.client.get_health().await?),
            Self::GetPrincipal => Reply::of(cx.client.get_principal().await?),
            Self::CreateBrowserSession { body } => {
                let file = cx.secret_output("createBrowserSession")?;
                let login = body.read()?;
                session(file, cx.client.create_browser_session(&login).await?)
            }
            Self::GetBrowserSession => {
                let file = cx.secret_output("getBrowserSession")?;
                session(file, cx.client.get_browser_session().await?)
            }
            Self::DeleteBrowserSession => Reply::of(cx.client.delete_browser_session().await?),
            Self::ListAgents { page } => Reply::of(
                cx.client
                    .list_agents(&PageQuery {
                        cursor: page.cursor,
                        limit: page.limit,
                    })
                    .await?,
            ),
            Self::CreateAgent { body } => {
                let file = cx.secret_output("createAgent")?;
                let issued = cx.client.create_agent(&body.read()?).await?;
                file.fill_secret(&issued.token)?;
                Reply::remainder(json!({ "actor": issued.actor }))
            }
            Self::RevokeAgent {
                agent_id,
                body,
                keyed,
            } => Reply::of(
                cx.client
                    .revoke_agent(agent_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
        }
    }
}

fn session(file: Reserved, session: BrowserSession) -> Result<Reply, Failure> {
    file.fill_secret(&session.csrf_token)?;
    Reply::remainder(json!({ "actor": session.actor, "expires_at": session.expires_at }))
}
