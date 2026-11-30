use clap::Subcommand;
use serde_json::{Value, json};
use shepherd_client::PageQuery;
use shepherd_client::types::BrowserSession;
use uuid::Uuid;

use super::args::{Body, Keyed, Page};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum IdentityOps {
    /// Report daemon health.
    #[command(name = "getHealth")]
    GetHealth,
    /// Show the actor the token authenticates as.
    #[command(name = "getPrincipal")]
    GetPrincipal,
    /// Exchange the owner token for a browser session; the CLI keeps no cookie, so it prints only the actor and expiry.
    #[command(name = "createBrowserSession")]
    CreateBrowserSession {
        #[command(flatten)]
        body: Body,
    },
    /// Show the browser session; a bearer caller has none, so this is not found.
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
                let login = body.read()?;
                Reply::of(session(cx.client.create_browser_session(&login).await?))
            }
            Self::GetBrowserSession => Reply::of(session(cx.client.get_browser_session().await?)),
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
                file.fill_secret(&issued.token).map_err(|detail| {
                    Failure::Unsaved(format!(
                        "agent {id} was created, but saving its token failed: {detail}. If the file is gone, revoke the agent (revokeAgent --agent-id {id}) and create another.",
                        id = issued.actor.id
                    ))
                })?;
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

/// The CSRF token only works beside the session cookie, which the CLI never keeps.
fn session(session: BrowserSession) -> Value {
    json!({ "actor": session.actor, "expires_at": session.expires_at })
}
