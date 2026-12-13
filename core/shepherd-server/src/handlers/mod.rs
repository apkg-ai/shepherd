pub(crate) mod claims;
pub(crate) mod content;
pub(crate) mod events;
pub(crate) mod hierarchy;
pub(crate) mod identity;
pub(crate) mod portability;
pub(crate) mod reviews;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Response, StatusCode};
use shepherd_core::error::DomainError;
use shepherd_core::model::Actor;
use shepherd_core::storage::Store;
use uuid::Uuid;

use crate::generated::server::api::SystemApi;
use crate::generated::server::errors::GetHealthResponse;
use crate::generated::types as wire;
use crate::middleware::{current_context, problem_body_response, problem_response};
use crate::{AppState, ServiceState, convert};

#[async_trait::async_trait]
impl SystemApi for AppState {
    // plan/13: 503 on fail, so `curl -f` and supervisors see an unready daemon.
    // The reason stays in the log; doctor reports the details.
    async fn get_health(&self) -> GetHealthResponse {
        let unavailable = |code: &str, detail: &str| {
            GetHealthResponse::ServiceUnavailable(crate::middleware::problem(
                StatusCode::SERVICE_UNAVAILABLE,
                code,
                detail,
                convert::request_id(),
            ))
        };
        match self.service.as_ref() {
            ServiceState::Diagnostic { store: Some(_), .. } => unavailable(
                "integrity_failure",
                "the daemon is in diagnostic-only mode: reads and project export work, writes are \
                 refused; see its log, or stop it, run `shepherd-server doctor` and restore a backup",
            ),
            ServiceState::Diagnostic { store: None, .. } => unavailable(
                "integrity_failure",
                "the daemon is in diagnostic-only mode and cannot read its database, so every API \
                 call is refused; see its log, or stop it, run `shepherd-server doctor` and restore \
                 a backup",
            ),
            ServiceState::Normal(store) => match store.ping().await {
                Ok(()) => GetHealthResponse::Ok(wire::Health {
                    status: wire::HealthStatus::Pass,
                    version: shepherd_core::version().to_string(),
                    schema_version: shepherd_core::storage::SCHEMA_VERSION as i32,
                }),
                Err(err) => {
                    let cause = DomainError::Storage(err).log_cause();
                    crate::middleware::record_outcome(|outcome| outcome.cause = cause);
                    unavailable("storage_busy", "the database did not answer")
                }
            },
        }
    }
}

/// Truthful problem+json 404 for unrouted API paths instead of the static-UI
/// fallback.
pub(crate) async fn api_not_found() -> Response<Body> {
    let request_id = convert::request_id();
    problem_body_response(
        StatusCode::NOT_FOUND,
        &crate::middleware::problem(
            StatusCode::NOT_FOUND,
            "not_found",
            "unknown API route",
            request_id,
        ),
    )
}

/// The gate-authenticated caller and an owned store, for the handwritten
/// streamed routes whose work outlives the handler.
pub(crate) fn streamed_caller(state: &AppState) -> Result<(Actor, Arc<Store>), DomainError> {
    // The gate authenticates every /api path; this is unreachable defense.
    let principal = current_context()
        .0
        .principal
        .clone()
        .ok_or(DomainError::Unauthenticated)?;
    Ok((principal, state.store_owned()?))
}

pub(crate) fn invalid_path_uuid(name: &str, request_id: Uuid) -> Response<Body> {
    problem_response(
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
        &format!("{name} must be a UUID"),
        request_id,
    )
}
