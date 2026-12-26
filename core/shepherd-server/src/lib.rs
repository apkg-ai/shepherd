mod convert;
mod drain;
// The generated module trips these style lints by design.
#[allow(
    clippy::collapsible_if,
    clippy::double_must_use,
    clippy::too_many_arguments
)]
pub mod generated;
mod handlers;
pub mod logging;
mod middleware;
pub mod shutdown;
mod streaming;
pub mod sweeper;
#[cfg(feature = "test-support")]
pub mod testing;
mod watchdog;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::{any, get, post};
use shepherd_core::error::DomainError;
use shepherd_core::storage::Store;
use tower_http::services::ServeDir;

use crate::generated::server::router::{
    claims_api_router, dependencies_api_router, documents_api_router, epics_api_router,
    goals_api_router, history_api_router, identity_api_router, projects_api_router,
    reviews_api_router, sessions_api_router, system_api_router, task_types_api_router,
    tasks_api_router, work_api_router,
};
pub use crate::middleware::{AuthConfig, REDACTED_HEADERS, redact_header};
use crate::shutdown::Shutdown;

pub enum ServiceState {
    Normal(Arc<Store>),
    /// A missing replay key or failed startup checks (plan/12, plan/13):
    /// health fails and writes answer 503 integrity_failure. Reads go to the
    /// read-only store; without one, every API operation answers 503.
    Diagnostic {
        reason: String,
        store: Option<Arc<Store>>,
    },
}

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ServiceState>,
    pub auth: Arc<AuthConfig>,
    /// Ends long-lived event streams so shutdown can drain (plan/13).
    pub shutdown: Shutdown,
    /// An import upload silent this long times out (plan/07); a streamed
    /// response whose reader takes no chunk this long is abandoned.
    stream_idle: Duration,
}

impl AppState {
    pub fn new(store: Arc<Store>, auth: AuthConfig) -> Self {
        Self::with_service(ServiceState::Normal(store), auth)
    }

    pub fn diagnostic(reason: String, store: Option<Arc<Store>>, auth: AuthConfig) -> Self {
        Self::with_service(ServiceState::Diagnostic { reason, store }, auth)
    }

    fn with_service(service: ServiceState, auth: AuthConfig) -> Self {
        Self {
            service: Arc::new(service),
            auth: Arc::new(auth),
            shutdown: Shutdown::default(),
            stream_idle: Duration::from_secs(30),
        }
    }

    pub fn with_stream_idle(mut self, limit: Duration) -> Self {
        self.stream_idle = limit;
        self
    }

    pub fn with_shutdown(mut self, shutdown: Shutdown) -> Self {
        self.shutdown = shutdown;
        self
    }

    fn stream_limits(&self) -> streaming::StreamLimits {
        streaming::StreamLimits {
            stall: self.stream_idle,
            shutdown: self.shutdown.clone(),
        }
    }

    fn store(&self) -> Result<&Store, DomainError> {
        self.service
            .store()
            .map(Arc::as_ref)
            .ok_or_else(diagnostic_unavailable)
    }

    /// Owned handle for tasks that outlive the request (the streamed routes).
    fn store_owned(&self) -> Result<Arc<Store>, DomainError> {
        self.service
            .store()
            .map(Arc::clone)
            .ok_or_else(diagnostic_unavailable)
    }
}

impl ServiceState {
    pub fn store(&self) -> Option<&Arc<Store>> {
        match self {
            ServiceState::Normal(store) => Some(store),
            ServiceState::Diagnostic { store, .. } => store.as_ref(),
        }
    }
}

fn diagnostic_unavailable() -> DomainError {
    DomainError::Storage(shepherd_core::storage::StorageError::Corrupt(
        "service is in diagnostic-only mode".into(),
    ))
}

pub(crate) const OPENAPI_SPEC: &str = include_str!("../../../openapi/shepherd.yaml");

pub fn router(state: AppState, ui_dir: impl AsRef<Path>) -> Router {
    let cors = middleware::cors_layer(&state.auth);
    Router::new()
        // No RateLimit headers anywhere: the daemon enforces no quota, and
        // plan/12 forbids advertising one that is not real.
        .merge(system_api_router(state.clone()))
        .merge(identity_api_router(state.clone()))
        .merge(projects_api_router(state.clone()))
        .merge(goals_api_router(state.clone()))
        .merge(task_types_api_router(state.clone()))
        .merge(epics_api_router(state.clone()))
        .merge(tasks_api_router(state.clone()))
        .merge(dependencies_api_router(state.clone()))
        .merge(work_api_router(state.clone()))
        .merge(claims_api_router(state.clone()))
        .merge(sessions_api_router(state.clone()))
        .merge(documents_api_router(state.clone()))
        .merge(reviews_api_router(state.clone()))
        .merge(history_api_router(state.clone()))
        .route("/api/v1/openapi.yaml", get(openapi_spec))
        // The streamed routes are the handwritten exceptions to the
        // generated handlers (plan/07): same gate, streamed bodies.
        .route("/api/v1/projects/{project_id}/events", {
            let state = state.clone();
            get(move |path, query, headers| {
                handlers::events::get_events(state, path, query, headers)
            })
        })
        .route("/api/v1/projects/{project_id}/export", {
            let state = state.clone();
            get(move |path| handlers::portability::export_project(state, path))
        })
        .route("/api/v1/imports", {
            let state = state.clone();
            post(move |request: axum::extract::Request| {
                handlers::portability::import_project(state, request)
            })
        })
        // Unrouted API paths answer problem+json, never the static shell.
        .route("/api/{*rest}", any(handlers::api_not_found))
        // The fallback must precede the layers — Router::layer wraps only what comes before it.
        .fallback_service(ServeDir::new(ui_dir.as_ref()))
        .layer(axum::middleware::from_fn(middleware::problem_shaper))
        // The gate must be outermost so CORS preflights pass its Host/Origin
        // checks and carry X-Request-Id/CSP too; cors answers them from inside.
        .layer(cors)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::gate,
        ))
}

async fn openapi_spec() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/yaml")], OPENAPI_SPEC)
}
