mod parse;
mod schemas;
mod upload;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use shepherd_core::model::{Actor, ProjectId};
use shepherd_core::portability::ImportStaging;
use shepherd_core::storage::Store;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

use self::parse::{Failure, Item, Parsed};
use self::upload::Stop;
use crate::AppState;
use crate::convert::{command_context, request_id};
use crate::handlers::streamed_caller;
use crate::middleware::{domain_response, problem_response};
use crate::streaming::{Halt, JsonChunks};
use crate::watchdog::IdleWatchdog;

const PATH: &str = "/api/v1/imports";
const ITEMS_IN_FLIGHT: usize = 64;
const MAP_PAGE: i64 = 512;

/// importProject (plan/07, plan/13): a staged streaming upload, committed
/// atomically, answered with the streamed id map.
pub(crate) async fn import_project(state: AppState, request: Request) -> Response {
    let request_id = request_id();
    let (caller, store, key, staging) = match admit(&state, request.headers(), request_id).await {
        Ok(admitted) => admitted,
        Err(refusal) => {
            crate::drain::discard_body(request, state.stream_idle).await;
            return refusal;
        }
    };
    let (staging, hash) = match receive(staging, request.into_body(), state.stream_idle).await {
        Ok(received) => received,
        Err(failure) => return failure_response(failure, request_id),
    };
    let ctx = command_context(&caller, key, None, Some(hash.clone()), &store);
    match staging.commit(&store, &ctx, &hash).await {
        Ok(outcome) => {
            let project = outcome.into_inner().project_id;
            let (writer, response) =
                JsonChunks::response(StatusCode::CREATED, state.stream_limits());
            tokio::spawn(write_result(writer, store, caller, project, request_id));
            response
        }
        Err(err) => domain_response(&err, request_id),
    }
}

/// The refusals that answer before the upload is read; the caller drains the body.
async fn admit(
    state: &AppState,
    headers: &HeaderMap,
    request_id: Uuid,
) -> Result<(Actor, Arc<Store>, Uuid, ImportStaging), Response> {
    let (caller, store) =
        streamed_caller(state).map_err(|err| domain_response(&err, request_id))?;
    if !is_json(headers) {
        return Err(problem_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "send the export document as application/json",
            request_id,
        ));
    }
    let Some(key) = idempotency_key(headers) else {
        return Err(problem_response(
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "Idempotency-Key must be a UUID",
            request_id,
        ));
    };
    let staging = store
        .begin_import(&caller)
        .await
        .map_err(|err| domain_response(&err, request_id))?;
    Ok((caller, store, key, staging))
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<mime::Mime>().ok())
        .is_some_and(|media| media.essence_str() == mime::APPLICATION_JSON.essence_str())
}

// The gate already answered a missing key (428) or a malformed one (400).
fn idempotency_key(headers: &HeaderMap) -> Option<Uuid> {
    headers
        .get("Idempotency-Key")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}

/// Stages the body record by record; the upload pump and the parser thread
/// both end when this returns.
async fn receive(
    mut staging: ImportStaging,
    body: Body,
    idle: Duration,
) -> Result<(ImportStaging, String), Failure> {
    let watchdog = IdleWatchdog::new(idle);
    let (chunk_tx, chunk_rx) = upload::channel();
    let (item_tx, mut items) = mpsc::channel(ITEMS_IN_FLIGHT);
    let mut pump = JoinSet::new();
    pump.spawn(upload::pump(body, chunk_tx, watchdog.clone(), idle));
    std::thread::Builder::new()
        .name("shepherd-import".into())
        .spawn(move || parse::run(chunk_rx, item_tx, "POST", PATH))
        .map_err(|_| Failure::Internal)?;
    match collect(&mut staging, &mut items, &watchdog).await {
        Ok(hash) => Ok((staging, hash)),
        Err(failure) => {
            // Drop items first: the parser's next send fails, it exits, and the pump drains.
            drop(staging);
            drop(items);
            let _ = tokio::time::timeout(idle, pump.join_next()).await;
            Err(failure)
        }
    }
}

async fn collect(
    staging: &mut ImportStaging,
    items: &mut mpsc::Receiver<Parsed>,
    watchdog: &IdleWatchdog,
) -> Result<String, Failure> {
    while let Some(parsed) = items.recv().await {
        watchdog.touch();
        let staged = match parsed? {
            Item::Version(version) => staging.version(&version),
            Item::Section(section) => staging.section(section),
            Item::Record(index, record) => staging.add(index, *record).await,
            Item::Done(hash) => return Ok(hash),
        };
        staged.map_err(Failure::Rejected)?;
    }
    Err(Failure::Internal)
}

fn failure_response(failure: Failure, request_id: Uuid) -> Response {
    let (status, code, detail) = match failure {
        Failure::Rejected(err) => return domain_response(&err, request_id),
        Failure::Malformed(detail) => (StatusCode::BAD_REQUEST, "malformed_request", detail),
        Failure::Stopped(Stop::Broken) => (
            StatusCode::BAD_REQUEST,
            "malformed_request",
            "the request body ended before the document did".into(),
        ),
        Failure::Stopped(Stop::TooLarge) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "each import record must fit in 2 MiB".into(),
        ),
        Failure::Stopped(Stop::Stalled) => (
            StatusCode::REQUEST_TIMEOUT,
            "import_timeout",
            "the upload stalled; nothing was imported".into(),
        ),
        Failure::Internal => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "the import stopped unexpectedly; nothing was imported".into(),
        ),
    };
    problem_response(status, code, &detail, request_id)
}

#[derive(Serialize)]
struct MapEntry {
    old_id: Uuid,
    new_id: Uuid,
}

async fn write_result(
    mut writer: JsonChunks,
    store: Arc<Store>,
    caller: Actor,
    project: ProjectId,
    request_id: Uuid,
) {
    let outcome = async {
        writer.text("{\"project_id\":").await?;
        writer.value(&project.as_uuid()).await?;
        writer.text(",\"id_map\":[").await?;
        let (mut after, mut first) = (None, true);
        loop {
            let page = store
                .import_map_page(&caller, &project, after, MAP_PAGE)
                .await?;
            let full = page.len() == MAP_PAGE as usize;
            after = page.last().map(|&(old_id, _)| old_id);
            let entries = page
                .into_iter()
                .map(|(old_id, new_id)| MapEntry { old_id, new_id });
            writer.elements(entries, &mut first).await?;
            if !full {
                break;
            }
        }
        writer.text("]}").await?;
        Ok::<(), Halt>(())
    }
    .await;
    writer.end(outcome, request_id).await;
}
