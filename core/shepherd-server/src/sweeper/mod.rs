mod failures;

use std::sync::Arc;
use std::time::Duration;

use shepherd_core::error::DomainError;
use shepherd_core::storage::Store;
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};

use self::failures::{Report, SweepFailures};
use crate::shutdown::Shutdown;

const SWEEP_BATCH: u32 = 100;

#[derive(Clone, Copy)]
pub struct SweepSchedule {
    pub interval: Duration,
    /// How often a failure that keeps repeating is logged again, with its count.
    pub summary_every: Duration,
}

impl SweepSchedule {
    /// plan/04: lapsed leases close every 5 seconds.
    pub const DEFAULT: SweepSchedule = SweepSchedule {
        interval: Duration::from_secs(5),
        summary_every: Duration::from_secs(60),
    };
}

/// Sweeps every `schedule.interval`, starting at once, until shutdown; a sweep
/// in progress finishes first. Failures are logged and retried, never fatal (plan/13).
pub fn spawn_claim_sweeper(
    store: Arc<Store>,
    shutdown: Shutdown,
    schedule: SweepSchedule,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(schedule.interval);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut failures = SweepFailures::new(schedule.summary_every);
        loop {
            tokio::select! {
                _ = ticks.tick() => {}
                () = shutdown.fired() => return,
            }
            let report = match sweep_expired_claims(&store, SWEEP_BATCH).await {
                Ok(_) => failures.succeeded(),
                Err(err) => failures.failed(err.code(), err.log_cause(), Instant::now()),
            };
            if let Some(report) = report {
                emit(report);
            }
        }
    })
}

fn emit(report: Report) {
    match report {
        Report::Failed { code, cause } => {
            tracing::warn!(code, cause = cause.as_deref(), "claim sweep failed");
        }
        Report::StillFailing {
            code,
            cause,
            failures,
        } => {
            tracing::warn!(
                code,
                cause = cause.as_deref(),
                failures,
                "claim sweep still failing"
            );
        }
        Report::Recovered { failed_sweeps } => {
            tracing::info!(failed_sweeps, "claim sweep recovered");
        }
    }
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
