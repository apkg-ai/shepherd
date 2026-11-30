use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let cli = shepherd_cli::Cli::parse();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("start the async runtime");
    ExitCode::from(runtime.block_on(shepherd_cli::run(cli)))
}
