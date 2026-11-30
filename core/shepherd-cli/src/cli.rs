use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use shepherd_client::DEFAULT_BASE_URL;

use crate::aliases;
use crate::ops::Op;

/// Command-line client for the local shepherd daemon.
#[derive(Parser, Debug)]
#[command(name = "shepherd", version)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Debug)]
pub struct Global {
    /// Daemon base URL; only http://127.0.0.1 or http://localhost are accepted.
    #[arg(long, env = "SHEPHERD_URL", default_value = DEFAULT_BASE_URL, global = true)]
    pub url: String,

    /// File holding the owner or agent token; it must not be group/world readable.
    #[arg(long, env = "SHEPHERD_TOKEN_FILE", global = true)]
    pub token_file: Option<PathBuf>,

    /// Print the response as JSON on stdout; diagnostics stay on stderr.
    #[arg(long, global = true)]
    pub json: bool,

    /// Write the result to this new file instead of stdout; credential operations write their secret here.
    #[arg(long, global = true)]
    pub output: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Call one contract operation by its operationId.
    Api {
        #[command(subcommand)]
        op: Op,
    },
    /// Find claimable work.
    Work {
        #[command(subcommand)]
        command: aliases::Work,
    },
    /// Read, inspect and claim a task.
    Task {
        #[command(subcommand)]
        command: aliases::Task,
    },
    /// Renew, release or report a held claim through its lease file.
    Claim {
        #[command(subcommand)]
        command: aliases::Claim,
    },
    /// Append to a document.
    Document {
        #[command(subcommand)]
        command: aliases::Document,
    },
    /// Review a submission.
    Submission {
        #[command(subcommand)]
        command: aliases::Submission,
    },
}
