use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let args = shepherd_mcp::Args::parse();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("start the async runtime");
    ExitCode::from(runtime.block_on(shepherd_mcp::run(args)))
}
