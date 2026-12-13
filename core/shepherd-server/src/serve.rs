use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, bail};
use shepherd_core::commands::IdentityPaths;
use shepherd_core::model::SystemClock;
use shepherd_core::storage::{
    AesGcmCodec, DaemonLock, FileReplayKeyProvider, StorageError, Store, StoreOptions, maintenance,
    open,
};
use shepherd_server::shutdown::{self, Drain, Shutdown};
use shepherd_server::{AppState, AuthConfig, sweeper};
use tokio::net::TcpListener;

pub struct ServeArgs {
    pub data_dir: PathBuf,
    pub port: u16,
    pub ui_dir: PathBuf,
    pub dev: bool,
    pub reissue_owner_token: bool,
}

enum Bootstrapped {
    Normal(Arc<Store>),
    Diagnostic(String),
}

pub async fn run(args: ServeArgs) -> anyhow::Result<()> {
    let paths = IdentityPaths::new(&args.data_dir);
    // One daemon per data directory (plan/05 advisory lock).
    let lock = DaemonLock::acquire(&paths.daemon_lock())
        .with_context(|| "another shepherd-server owns this data directory")?;
    // Before the fresh-install decision: a half-swapped directory can lack a
    // database and must never be provisioned as new.
    if let Some(recovery) = maintenance::finish_interrupted_restore(&args.data_dir, &lock)
        .context("an interrupted restore could not be finished")?
    {
        println!(
            "finished an interrupted restore; previous data preserved at {}",
            args.data_dir.join(recovery).display()
        );
    }

    let db_path = args.data_dir.join("shepherd.db");
    let bootstrapped = bootstrap(&paths, &db_path, args.reissue_owner_token).await?;

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, args.port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    let local_addr = listener.local_addr().context("failed to read bound addr")?;
    let auth = AuthConfig::new(local_addr.port(), args.dev);
    let shutdown = Shutdown::default();
    shutdown::on_signals(&shutdown)?;
    let (state, store, sweeper) = match bootstrapped {
        Bootstrapped::Normal(store) => {
            let sweeper = sweeper::spawn_claim_sweeper(
                store.clone(),
                shutdown.clone(),
                sweeper::SweepSchedule::DEFAULT,
            );
            (
                AppState::new(store.clone(), auth),
                Some(store),
                Some(sweeper),
            )
        }
        Bootstrapped::Diagnostic(reason) => {
            tracing::error!(reason = %reason, "diagnostic-only mode");
            (AppState::diagnostic(reason, auth), None, None)
        }
    };
    let app = shepherd_server::router(state.with_shutdown(shutdown.clone()), &args.ui_dir);
    // Resolved nonsecret paths only (plan/13); token values never print.
    println!("shepherd-server listening on http://{local_addr}");
    println!("data dir: {}", args.data_dir.display());
    println!("database: {}", db_path.display());
    println!("ui dir: {}", args.ui_dir.display());

    shutdown::serve_until_stopped(
        listener,
        app,
        &shutdown,
        Drain::DEFAULT,
        store,
        sweeper,
        lock,
    )
    .await
}

async fn bootstrap(
    paths: &IdentityPaths,
    db_path: &Path,
    reissue_owner_token: bool,
) -> anyhow::Result<Bootstrapped> {
    let replay_key = paths.replay_key();
    // Never silently regenerate a lost replay key (plan/12): existing installs
    // without one run diagnostic-only.
    let provider = if replay_key.exists() {
        FileReplayKeyProvider::load(&replay_key).context("replay key")?
    } else if db_path.exists() {
        return diagnostic(
            format!(
                "replay key {} is missing; restore it from backup to leave \
                 diagnostic-only mode",
                replay_key.display()
            ),
            reissue_owner_token,
        );
    } else {
        FileReplayKeyProvider::provision(&replay_key).context("replay key")?
    };

    let opened = open(StoreOptions {
        db_path: db_path.to_path_buf(),
        mvp_db_path: None,
        clock: Arc::new(SystemClock),
        codec: Arc::new(AesGcmCodec::new(Arc::new(provider))),
    })
    .await;
    let store = match opened {
        Ok(store) => Arc::new(store),
        // plan/13: a failed startup check serves health=fail and 503s.
        Err(err @ StorageError::Integrity(_)) => {
            return diagnostic(
                format!("{err}; restore a backup to leave diagnostic-only mode"),
                reissue_owner_token,
            );
        }
        Err(err) => {
            return Err(err).with_context(|| format!("failed to open {}", db_path.display()));
        }
    };
    if reissue_owner_token {
        store
            .reissue_owner_token(paths)
            .await
            .context("failed to reissue the owner token")?;
        println!("owner token reissued at {}", paths.owner_token().display());
    }
    // Fail-loud bootstrap: a missing or mismatched owner-token file aborts
    // startup naming --reissue-owner-token.
    store
        .ensure_owner(paths)
        .await
        .context("owner bootstrap failed")?;
    Ok(Bootstrapped::Normal(store))
}

// Rotation needs a working store; ignoring the flag would let the owner
// believe a compromised credential was replaced (plan/12).
fn diagnostic(reason: String, reissue_owner_token: bool) -> anyhow::Result<Bootstrapped> {
    if reissue_owner_token {
        bail!("cannot reissue the owner token: {reason}");
    }
    Ok(Bootstrapped::Diagnostic(reason))
}
