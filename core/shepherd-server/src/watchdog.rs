use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// Ends guarded work once `limit` passes without a `touch`.
#[derive(Clone)]
pub(crate) struct IdleWatchdog {
    last: Arc<Mutex<Instant>>,
    limit: Duration,
}

impl IdleWatchdog {
    pub(crate) fn new(limit: Duration) -> Self {
        Self {
            last: Arc::new(Mutex::new(Instant::now())),
            limit,
        }
    }

    pub(crate) fn touch(&self) {
        *self.last() = Instant::now();
    }

    /// `work`'s output, or None when the watchdog goes idle first.
    pub(crate) async fn guard<F: Future>(&self, work: F) -> Option<F::Output> {
        tokio::select! {
            biased;
            output = work => Some(output),
            () = self.idle() => None,
        }
    }

    async fn idle(&self) {
        loop {
            let deadline = *self.last() + self.limit;
            if Instant::now() >= deadline {
                return;
            }
            tokio::time::sleep_until(deadline).await;
        }
    }

    fn last(&self) -> MutexGuard<'_, Instant> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(30);

    #[tokio::test(start_paused = true)]
    async fn idle_work_is_cut_off_at_the_limit() {
        let watchdog = IdleWatchdog::new(LIMIT);
        let started = Instant::now();
        assert_eq!(watchdog.guard(std::future::pending::<()>()).await, None);
        assert_eq!(started.elapsed(), LIMIT);
    }

    #[tokio::test(start_paused = true)]
    async fn each_touch_restarts_the_limit() {
        let watchdog = IdleWatchdog::new(LIMIT);
        let toucher = watchdog.clone();
        let steady = async move {
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_secs(20)).await;
                toucher.touch();
            }
        };
        assert_eq!(watchdog.guard(steady).await, Some(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stall_after_progress_is_cut_off_from_the_last_touch() {
        let watchdog = IdleWatchdog::new(LIMIT);
        let started = Instant::now();
        let toucher = watchdog.clone();
        let stalls = async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            toucher.touch();
            std::future::pending::<()>().await;
        };
        assert_eq!(watchdog.guard(stalls).await, None);
        assert_eq!(started.elapsed(), Duration::from_secs(50));
    }
}
