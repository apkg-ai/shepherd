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
    async fn get_health(&self) -> GetHealthResponse {
        // Diagnostic mode is unhealthy for API purposes (plan/12); the reason
        // stays in logs, the stable contract carries no free-text field.
        let status = match self.service.as_ref() {
            ServiceState::Normal(store) if store.ping().await.is_ok() => wire::HealthStatus::Pass,
            ServiceState::Normal(_) | ServiceState::Diagnostic { .. } => wire::HealthStatus::Fail,
        };
        GetHealthResponse::Ok(wire::Health {
            status,
            version: shepherd_core::version().to_string(),
            schema_version: shepherd_core::storage::SCHEMA_VERSION as i32,
        })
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
