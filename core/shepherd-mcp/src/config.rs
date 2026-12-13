use std::path::PathBuf;

use clap::Parser;
use shepherd_client::types::ActorKind;
use shepherd_client::{Client, DEFAULT_BASE_URL, Error};

/// MCP stdio server through which one registered agent works with the local shepherd daemon.
#[derive(Parser, Debug)]
#[command(name = "shepherd-mcp", version)]
pub struct Args {
    /// Daemon base URL; only http://127.0.0.1 or http://localhost are accepted.
    #[arg(long, env = "SHEPHERD_URL", default_value = DEFAULT_BASE_URL)]
    pub url: String,

    /// Absolute path of this agent's token file; it must not be group/world readable.
    #[arg(long, env = "SHEPHERD_TOKEN_FILE")]
    pub token_file: PathBuf,
}

/// Why the server will not start; the exit codes follow the CLI's classes.
#[derive(Debug)]
pub struct Refusal {
    pub message: String,
    pub exit_code: u8,
}

impl Refusal {
    fn new(exit_code: u8, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code,
        }
    }
}

/// Builds the client and proves, before serving any tool, that its token is a live agent
/// credential and the daemon accepts writes.
pub async fn connect(args: &Args) -> Result<Client, Refusal> {
    if !args.token_file.is_absolute() {
        return Err(Refusal::new(
            2,
            "--token-file must be an absolute path: MCP clients choose the working directory",
        ));
    }
    let client = Client::from_token_file(&args.url, &args.token_file).map_err(refused)?;
    let actor = client.get_principal().await.map_err(refused)?;
    if actor.kind != ActorKind::Agent {
        return Err(Refusal::new(
            3,
            "the token belongs to the owner; agents connect with their own token (createAgent)",
        ));
    }
    // A diagnostic-only daemon still reads, but refuses every claim and report.
    client.get_health().await.map_err(refused)?;
    Ok(client)
}

fn refused(err: Error) -> Refusal {
    let exit_code = match &err {
        Error::Usage { .. } => 2,
        Error::Transport { .. } | Error::Decode { .. } => 6,
        Error::Api(_) => match err.status() {
            Some(401 | 403) => 3,
            Some(500..) => 7,
            _ => 2,
        },
    };
    Refusal::new(exit_code, err.to_string())
}
