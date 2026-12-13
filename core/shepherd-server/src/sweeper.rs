use std::sync::Arc;
use std::time::Duration;

use shepherd_core::error::DomainError;
use shepherd_core::storage::Store;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::shutdown::Shutdown;

/// plan/04: lapsed leases close every 5 seconds.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const SWEEP_BATCH: u32 = 100;

/// Sweeps every `interval`, starting at once, until shutdown; a sweep in
/// progress finishes first. Failures are logged and retried, never fatal (plan/13).
pub fn spawn_claim_sweeper(
    store: Arc<Store>,
    shutdown: Shutdown,
    interval: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(interval);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = ticks.tick() => {}
                () = shutdown.fired() => return,
            }
            if let Err(err) = sweep_expired_claims(&store, SWEEP_BATCH).await {
                tracing::warn!(
                    code = err.code(),
                    cause = err.log_cause().as_deref(),
                    "claim sweep failed"
                );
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
