mod data_dir;
mod diagnostics;
mod serve;
mod ui_assets;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context;
use clap::{Parser, Subcommand};
use shepherd_core::storage::{self, maintenance};
use shepherd_server::logging::{JsonLogger, LogQueue};
use shepherd_server::shutdown;

/// Local-first hub for agent-driven work.
#[derive(Parser, Debug)]
#[command(name = "shepherd-server", version)]
struct Cli {
    /// Data directory for the database and credential files (plan/13).
    #[arg(long, env = "SHEPHERD_DATA_DIR", global = true)]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Start the HTTP daemon.
    Serve {
        /// Port to bind on 127.0.0.1.
        #[arg(long, env = "SHEPHERD_PORT", default_value_t = 7437)]
        port: u16,

        /// Directory of built UI assets served at `/` [default: share/shepherd/ui beside bin/].
        #[arg(long, env = "SHEPHERD_UI_DIR")]
        ui_dir: Option<PathBuf>,

        /// Allow the Vite dev origin http://localhost:5173.
        #[arg(long)]
        dev: bool,

        /// Rotate the owner credential and rewrite <data-dir>/owner-token.
        #[arg(long)]
        reissue_owner_token: bool,
    },
    /// Create a backup of the data directory, whether or not the daemon is running.
    Backup {
        /// Directory to write the backup into (must not already exist).
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore from an offline backup.
    Restore {
        /// Directory containing the backup to restore from.
        #[arg(long)]
        from: PathBuf,
    },
    /// Check a stopped daemon's data directory without changing it; exits 1 on any issue.
    Doctor {
        /// Print the report as one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Print the application, schema and export versions and source commit as JSON.
    Version,
}

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    // Logs go to stderr so stdout stays the CLI's own output.
    let logs = LogQueue::spawn(std::io::stderr(), LogQueue::CAPACITY).context("log writer")?;
    tracing::subscriber::set_global_default(JsonLogger::new(logs.clone(), tracing::Level::INFO))
        .context("log subscriber")?;
    let outcome = run(cli).await;
    // Bounded, so a stderr nobody reads cannot hold the exit.
    logs.flush_within(shutdown::LOG_FLUSH);
    outcome
}

async fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    match cli.command {
        Command::Version => println!("{}", version_metadata()),
        // Doctor reports a missing or loose directory instead of creating or refusing it.
        Command::Doctor { json } => {
            return diagnostics::run(&resolve_data_dir(cli.data_dir)?, json).await;
        }
        Command::Serve {
            port,
            ui_dir,
            dev,
            reissue_owner_token,
        } => {
            // Before the data directory exists, so a broken install writes nothing.
            // Only locates the UI (plan/13); whoever can redirect it already runs the daemon.
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let exe = std::env::current_exe().context("failed to locate shepherd-server")?;
            let ui_dir = ui_assets::resolve(ui_dir, &exe)?;
            serve::run(serve::ServeArgs {
                data_dir: private_data_dir(cli.data_dir)?,
                port,
                ui_dir,
                dev,
                reissue_owner_token,
            })
            .await?;
        }
        Command::Backup { output } => run_backup(private_data_dir(cli.data_dir)?, output).await?,
        Command::Restore { from } => run_restore(private_data_dir(cli.data_dir)?, from).await?,
    }
    Ok(ExitCode::SUCCESS)
}

fn resolve_data_dir(flag: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    match flag {
        Some(dir) => Ok(dir),
        None => {
            data_dir::default_data_dir(std::env::var_os("HOME"), std::env::var_os("XDG_DATA_HOME"))
        }
    }
}

fn private_data_dir(flag: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    data_dir::ensure_private_dir(resolve_data_dir(flag)?)
}

fn version_metadata() -> serde_json::Value {
    serde_json::json!({
        "version": shepherd_core::version(),
        "schema_version": storage::SCHEMA_VERSION,
        "export_version": storage::EXPORT_VERSION,
        // Set by scripts/package-release.sh for release builds.
        "commit": option_env!("SHEPHERD_SOURCE_COMMIT").unwrap_or("unknown"),
    })
}

async fn run_backup(data_dir: PathBuf, output: PathBuf) -> anyhow::Result<()> {
    maintenance::backup(&data_dir, &output)
        .await
        .with_context(|| format!("backup to {} failed", output.display()))?;
    println!("backup created at {}", output.display());
    Ok(())
}

async fn run_restore(data_dir: PathBuf, from: PathBuf) -> anyhow::Result<()> {
    let recovery = maintenance::restore(&data_dir, &from)
        .await
        .with_context(|| format!("restore from {} failed", from.display()))?;
    println!(
        "restore complete; previous data preserved at {}",
        data_dir.join(&recovery).display()
    );
    Ok(())
}
