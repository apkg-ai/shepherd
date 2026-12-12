//! Every served operation is an `api` subcommand with the contract's flags, and each one runs live.

#[path = "../common/mod.rs"]
mod common;
mod contract;
mod hierarchy;
mod identity;
mod parity;
mod portability;
mod work;

use common::World;

#[tokio::test(flavor = "multi_thread")]
async fn live_sweep_runs_every_served_operation() {
    let w = World::start().await;
    let agent = identity::open(&w).await;
    let seed = hierarchy::sweep(&w, &agent.token).await;
    work::sweep(&w, &seed).await;
    portability::sweep(&w, &seed.project).await;
    identity::close(&w, &agent).await;
    assert_eq!(w.called(), contract::served());
}
