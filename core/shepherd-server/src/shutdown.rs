use std::future::IntoFuture;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use shepherd_core::storage::{DaemonLock, Store};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Running,
    Draining,
    Stopped,
    Forced,
}

/// A staged stop every clone observes, whether it waits before or after a stage begins.
#[derive(Clone)]
pub struct Shutdown(Arc<watch::Sender<Stage>>);

impl Default for Shutdown {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(Stage::Running)))
    }
}

impl Shutdown {
    /// Stop accepting work; in-flight requests get the drain window.
    pub fn trigger(&self) {
        self.advance(Stage::Draining);
    }

    /// End the drain: streamed bodies abort and the store closes.
    pub fn stop(&self) {
        self.advance(Stage::Stopped);
    }

    /// Stop without waiting for open database work; SQLite discards uncommitted transactions.
    pub fn force(&self) {
        self.advance(Stage::Forced);
    }

    pub async fn fired(&self) {
        self.reached(Stage::Draining).await;
    }

    pub async fn stopped(&self) {
        self.reached(Stage::Stopped).await;
    }

    pub fn is_stopped(&self) -> bool {
        *self.0.borrow() >= Stage::Stopped
    }

    async fn forced(&self) {
        self.reached(Stage::Forced).await;
    }

    fn advance(&self, to: Stage) {
        self.0.send_if_modified(|stage| {
            let later = *stage < to;
            if later {
                *stage = to;
            }
            later
        });
    }

    async fn reached(&self, stage: Stage) {
        // The sender lives as long as self, so the wait cannot fail.
        let _ = self.0.subscribe().wait_for(|now| *now >= stage).await;
    }
}

/// plan/13: in-flight requests get `requests` once a stop begins, then open
/// database work gets `pool_close` before the store is abandoned.
#[derive(Clone, Copy)]
pub struct Drain {
    pub requests: Duration,
    pub pool_close: Duration,
}

impl Drain {
    pub const DEFAULT: Drain = Drain {
        requests: Duration::from_secs(10),
        pool_close: Duration::from_secs(4),
    };
}

/// How long the daemon waits for its last log lines before it exits.
pub const LOG_FLUSH: Duration = Duration::from_secs(1);

// The README promises an exit within 15 s of the first stop signal.
const _: () = assert!(
    Drain::DEFAULT.requests.as_millis()
        + Drain::DEFAULT.pool_close.as_millis()
        + LOG_FLUSH.as_millis()
        == 15_000
);

/// The first SIGINT or SIGTERM drains; a second one stops at once.
pub fn on_signals(shutdown: &Shutdown) -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate()).context("SIGTERM handler")?;
    let mut interrupt = signal(SignalKind::interrupt()).context("SIGINT handler")?;
    let shutdown = shutdown.clone();
    tokio::spawn(async move {
        let mut next = async || {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
        };
        next().await;
        tracing::info!("shutdown requested; draining in-flight requests");
        shutdown.trigger();
        next().await;
        tracing::warn!("second stop signal; stopping without waiting for in-flight work");
        shutdown.force();
    });
    Ok(())
}

/// Serves until a stop, drains, then waits a bounded time for the sweeper and
/// the store. The lock is released once the store closed; if open work was
/// abandoned instead, it stays held until the process exits.
pub async fn serve_until_stopped(
    listener: TcpListener,
    app: Router,
    shutdown: &Shutdown,
    drain: Drain,
    store: Option<Arc<Store>>,
    sweeper: Option<JoinHandle<()>>,
    lock: DaemonLock,
) -> anyhow::Result<()> {
    let graceful = shutdown.clone();
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(async move { graceful.fired().await })
        .into_future();
    let drain_over = async {
        shutdown.fired().await;
        tokio::select! {
            () = tokio::time::sleep(drain.requests) => {}
            () = shutdown.stopped() => {}
        }
    };
    let result = tokio::select! {
        result = served => result.context("server error"),
        () = drain_over => {
            tracing::warn!("requests still in flight after the drain were abandoned");
            Ok(())
        }
    };
    shutdown.stop();

    let release = async {
        if let Some(sweeper) = sweeper {
            let _ = sweeper.await;
        }
        if let Some(store) = store {
            store.close().await;
        }
    };
    let closed = tokio::select! {
        biased;
        () = shutdown.forced() => {
            tracing::warn!("stopped without waiting for open database work");
            false
        }
        released = tokio::time::timeout(drain.pool_close, release) => {
            if released.is_err() {
                tracing::warn!("open database work outlived the drain; stopping without it");
            }
            released.is_ok()
        }
    };
    if closed {
        drop(lock);
    } else {
        // Abandoned connections may still write: no other process may take the
        // directory until this one exits and the kernel drops the lock.
        std::mem::forget(lock);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_stage_implies_the_ones_before_it() {
        let shutdown = Shutdown::default();
        shutdown.force();
        shutdown.trigger();
        let waits = async {
            shutdown.fired().await;
            shutdown.stopped().await;
            shutdown.forced().await;
        };
        tokio::time::timeout(Duration::from_secs(1), waits)
            .await
            .expect("a forced stop has passed every earlier stage");
    }

    #[tokio::test]
    async fn draining_is_not_stopped() {
        let shutdown = Shutdown::default();
        shutdown.trigger();
        let stopped = tokio::time::timeout(Duration::from_millis(50), shutdown.stopped()).await;
        assert!(stopped.is_err());
    }
}
