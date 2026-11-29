use std::sync::Arc;
use std::time::Duration;

use shepherd_core::error::DomainError;
use shepherd_core::storage::Store;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

/// plan/04: lapsed leases close every 5 seconds.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const SWEEP_BATCH: u32 = 100;

/// Sweeps on every interval, starting at once, until the handle is aborted.
/// A failed sweep is reported and retried next tick, never fatal (plan/13).
pub fn spawn_claim_sweeper(store: Arc<Store>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(SWEEP_INTERVAL);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if let Err(err) = sweep_expired_claims(&store, SWEEP_BATCH).await {
                eprintln!("claim sweep failed: {err}");
            }
        }
    })
}

/// Runs batch after batch until one comes back short; returns the total.
pub async fn sweep_expired_claims(store: &Store, batch: u32) -> Result<usize, DomainError> {
    let mut total = 0;
    loop {
        let closed = store.sweep_expired_claims(batch).await?;
        total += closed;
        if closed < batch as usize {
            return Ok(total);
        }
    }
}
