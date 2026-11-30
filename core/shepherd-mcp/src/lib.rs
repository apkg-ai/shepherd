#![forbid(unsafe_code)]
// stdout carries only MCP frames; diagnostics go to stderr.
#![deny(clippy::print_stdout, clippy::dbg_macro)]

mod args;
mod catalog;
mod config;
mod dispatch;
mod leases;
mod result;
mod server;

use rmcp::ServiceExt;
use rmcp::service::ServerInitializeError;

pub use config::Args;

/// Serves MCP over stdin/stdout until stdin closes; returns the process exit code.
pub async fn run(args: Args) -> u8 {
    let client = match config::connect(&args).await {
        Ok(client) => client,
        Err(refusal) => {
            eprintln!("shepherd-mcp: {}", refusal.message);
            return refusal.exit_code;
        }
    };
    let server = server::Shepherd::new(client, catalog::Catalog::load());
    let running = match server.serve(rmcp::transport::stdio()).await {
        Ok(running) => running,
        Err(ServerInitializeError::ConnectionClosed(_)) => return 0,
        Err(err) => {
            eprintln!("shepherd-mcp: {err}");
            return 1;
        }
    };
    match running.waiting().await {
        Ok(_) => 0,
        Err(err) => {
            eprintln!("shepherd-mcp: {err}");
            1
        }
    }
}
