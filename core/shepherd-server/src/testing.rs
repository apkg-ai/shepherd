//! A real daemon on a loopback socket for adapter tests (client, CLI, MCP).

use std::path::PathBuf;
use std::sync::Arc;

use shepherd_core::commands::IdentityPaths;
use shepherd_core::model::TestClock;
use shepherd_core::storage::{Store, open, testing};
use tempfile::TempDir;
use tokio::net::TcpListener;

use crate::{AppState, AuthConfig, router};

pub struct LiveServer {
    pub base_url: String,
    pub owner_token_path: PathBuf,
    pub store: Arc<Store>,
    pub clock: Arc<TestClock>,
    /// The data directory; dropping the server deletes it.
    pub dir: TempDir,
}

impl LiveServer {
    /// File-backed SQLite in a fresh data directory, owner bootstrapped, test clock.
    pub async fn spawn() -> Self {
        let dir = tempfile::tempdir().expect("temporary data directory");
        let clock = testing::test_clock();
        let store = Arc::new(
            open(testing::store_options(
                dir.path(),
                "shepherd.db",
                clock.clone(),
            ))
            .await
            .expect("open the test store"),
        );
        store
            .ensure_owner(&IdentityPaths::new(dir.path()))
            .await
            .expect("bootstrap the owner");
        let base_url = serve(|auth| AppState::new(store.clone(), auth)).await;
        Self {
            owner_token_path: dir.path().join("owner-token"),
            base_url,
            store,
            clock,
            dir,
        }
    }
}

/// A daemon in diagnostic-only mode: health fails and every API call answers 503.
pub async fn spawn_diagnostic(reason: &str) -> String {
    serve(|auth| AppState::diagnostic(reason.to_string(), auth)).await
}

/// Serves on a fresh loopback port, whose Host/Origin allowlist the state needs.
async fn serve(state: impl FnOnce(AuthConfig) -> AppState) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a loopback port");
    let port = listener.local_addr().expect("bound address").port();
    let app = router(state(AuthConfig::new(port, false)), "does-not-exist");
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve the test daemon");
    });
    format!("http://127.0.0.1:{port}")
}
