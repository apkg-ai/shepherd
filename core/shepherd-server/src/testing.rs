//! A real daemon on a loopback socket for adapter tests (client, CLI, MCP).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use shepherd_core::commands::IdentityPaths;
use shepherd_core::model::TestClock;
use shepherd_core::storage::{Store, open, open_diagnostic, testing};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::{AppState, AuthConfig, router};

pub mod parity;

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
        let listener = bind().await;
        let port = port(&listener);
        Self::start(listener, port).await
    }

    /// Like [`LiveServer::spawn`], but `base_url` reaches the daemon through a [`Relay`].
    pub async fn spawn_relayed() -> (Self, Relay) {
        let front = bind().await;
        let daemon = bind().await;
        let daemon_addr = daemon.local_addr().expect("bound address");
        let server = Self::start(daemon, port(&front)).await;
        let relay = Relay::default();
        tokio::spawn(relay.clone().run(front, daemon_addr));
        (server, relay)
    }

    /// This data directory served again in diagnostic-only mode, through the
    /// read-only store `serve` opens when the startup checks fail.
    pub async fn serve_diagnostic(&self, reason: &str) -> String {
        let store = open_diagnostic(testing::store_options(
            self.dir.path(),
            "shepherd.db",
            self.clock.clone(),
        ))
        .await
        .expect("open the test store read-only");
        let listener = bind().await;
        let port = port(&listener);
        let reason = reason.to_string();
        serve(listener, port, |auth| {
            AppState::diagnostic(reason, Some(Arc::new(store)), auth)
        });
        format!("http://127.0.0.1:{port}")
    }

    /// Serves on `listener`, accepting requests addressed to `public_port`.
    async fn start(listener: TcpListener, public_port: u16) -> Self {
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
        serve(listener, public_port, |auth| {
            AppState::new(store.clone(), auth)
        });
        Self {
            owner_token_path: dir.path().join("owner-token"),
            base_url: format!("http://127.0.0.1:{public_port}"),
            store,
            clock,
            dir,
        }
    }
}

/// A diagnostic daemon that cannot read its database: health fails and every
/// API call answers 503.
pub async fn spawn_diagnostic(reason: &str) -> String {
    let listener = bind().await;
    let port = port(&listener);
    serve(listener, port, |auth| {
        AppState::diagnostic(reason.to_string(), None, auth)
    });
    format!("http://127.0.0.1:{port}")
}

/// A loopback hop in front of the daemon whose replies a test can lose or hold back.
#[derive(Clone, Default)]
pub struct Relay {
    mode: Arc<AtomicU8>,
    /// How many connections [`Reply::Stall`] holds.
    stalled: Arc<watch::Sender<usize>>,
}

/// What the relay does with the daemon's replies; requests always reach the daemon and run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reply {
    Pass,
    /// Drops the reply with the connection: an outcome the client never sees.
    Cut,
    /// Discards the reply and everything after it on its connection, which stays open, so
    /// the call stays in flight whatever mode is set later.
    Stall,
}

impl Relay {
    pub fn set(&self, reply: Reply) {
        self.mode.store(reply as u8, Ordering::SeqCst);
    }

    /// Waits until [`Reply::Stall`] holds the replies of `calls` calls.
    pub async fn stalled(&self, calls: usize) {
        self.stalled
            .subscribe()
            .wait_for(|held| *held >= calls)
            .await
            .expect("the relay keeps its sender");
    }

    fn reply(&self) -> Reply {
        match self.mode.load(Ordering::SeqCst) {
            1 => Reply::Cut,
            2 => Reply::Stall,
            _ => Reply::Pass,
        }
    }

    async fn run(self, front: TcpListener, daemon: SocketAddr) {
        while let Ok((client, _)) = front.accept().await {
            let relay = self.clone();
            tokio::spawn(async move {
                if let Ok(upstream) = TcpStream::connect(daemon).await {
                    relay.pipe(client, upstream).await;
                }
            });
        }
    }

    /// Reads the mode per reply, so pooled keep-alive connections are affected too.
    async fn pipe(&self, mut client: TcpStream, mut upstream: TcpStream) {
        let mut request = [0u8; 16 * 1024];
        let mut reply = [0u8; 16 * 1024];
        let mut held = false;
        loop {
            tokio::select! {
                read = client.read(&mut request) => match read {
                    Ok(0) | Err(_) => return,
                    Ok(n) => if upstream.write_all(&request[..n]).await.is_err() {
                        return;
                    },
                },
                read = upstream.read(&mut reply) => match read {
                    Ok(0) | Err(_) => return,
                    Ok(_) if held => {}
                    Ok(n) => match self.reply() {
                        Reply::Pass => if client.write_all(&reply[..n]).await.is_err() {
                            return;
                        },
                        Reply::Cut => return,
                        Reply::Stall => {
                            held = true;
                            self.stalled.send_modify(|count| *count += 1);
                        }
                    },
                },
            }
        }
    }
}

async fn bind() -> TcpListener {
    TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a loopback port")
}

fn port(listener: &TcpListener) -> u16 {
    listener.local_addr().expect("bound address").port()
}

/// The state's Host/Origin allowlist names `public_port`, the port clients address.
fn serve(listener: TcpListener, public_port: u16, state: impl FnOnce(AuthConfig) -> AppState) {
    let app = router(state(AuthConfig::new(public_port, false)), "does-not-exist");
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve the test daemon");
    });
}
