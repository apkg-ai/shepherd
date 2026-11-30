#![forbid(unsafe_code)]

mod aliases;
mod cli;
mod context;
mod events;
mod exit;
mod ops;
mod output;
mod render;
mod secrets;

use std::io;

pub use cli::Cli;

use cli::Command;
use context::Context;
use exit::Failure;

/// Runs one parsed command and returns its process exit code (plan/09 table).
pub async fn run(cli: Cli) -> u8 {
    let json = cli.global.json;
    match execute(cli).await {
        Ok(()) => 0,
        Err(failure) => {
            failure.report(json, &mut io::stderr().lock());
            failure.exit_code()
        }
    }
}

async fn execute(cli: Cli) -> Result<(), Failure> {
    let mut cx = Context::new(&cli.global)?;
    let reply = match cli.command {
        Command::Api { op } => op.run(&mut cx).await,
        Command::Work { command } => command.run(&mut cx).await,
        Command::Task { command } => command.run(&mut cx).await,
        Command::Claim { command } => command.run(&mut cx).await,
        Command::Document { command } => command.run(&mut cx).await,
        Command::Submission { command } => command.run(&mut cx).await,
    }?;
    output::emit(reply, &mut cx, cli.global.json).await
}
