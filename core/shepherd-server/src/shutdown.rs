use std::sync::Arc;

use tokio::sync::watch;

/// A one-shot signal every clone observes, whether it waits before or after it fires.
#[derive(Clone)]
pub struct Shutdown(Arc<watch::Sender<bool>>);

impl Default for Shutdown {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }
}

impl Shutdown {
    pub fn trigger(&self) {
        self.0.send_replace(true);
    }

    pub async fn fired(&self) {
        // The sender lives as long as self, so the wait cannot fail.
        let _ = self.0.subscribe().wait_for(|fired| *fired).await;
    }
}
