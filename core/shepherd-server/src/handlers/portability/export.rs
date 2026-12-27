use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Response;
use shepherd_core::model::ProjectId;
use shepherd_core::portability::{ExportBatch, ExportReader, Section};
use shepherd_core::storage::EXPORT_VERSION;

use crate::convert::{content, hierarchy, request_id, wire_actor, work};
use crate::handlers::{invalid_path_uuid, streamed_caller};
use crate::middleware::domain_response;
use crate::streaming::{Halt, JsonChunks};
use crate::{AppState, ServiceState};

/// exportProject (plan/13): one read snapshot streamed as an ExportDocument.
/// Authorization and the project lookup finish before the first byte.
pub(crate) async fn export_project(state: AppState, Path(project_id): Path<String>) -> Response {
    let request_id = request_id();
    let (caller, store) = match streamed_caller(&state) {
        Ok(found) => found,
        Err(err) => return domain_response(&err, request_id),
    };
    let Ok(project) = project_id.parse() else {
        return invalid_path_uuid("project_id", request_id);
    };
    let project = ProjectId::from_uuid(project);
    let mut reader = match store.begin_export(&caller, &project).await {
        Ok(reader) => reader,
        Err(err) => return domain_response(&err, request_id),
    };
    // A diagnostic store failed its checks: find damage while 503 is still possible.
    if matches!(state.service.as_ref(), ServiceState::Diagnostic { .. })
        && let Err(err) = reader.verify().await
    {
        return domain_response(&err, request_id);
    }
    let (mut writer, response) = JsonChunks::response(StatusCode::OK, state.stream_limits());
    tokio::spawn(async move {
        let outcome = write_document(&mut reader, &mut writer).await;
        writer.end(outcome, request_id).await;
    });
    response
}

async fn write_document(reader: &mut ExportReader, writer: &mut JsonChunks) -> Result<(), Halt> {
    writer.text("{\"version\":").await?;
    writer.value(&EXPORT_VERSION).await?;
    writer.text(",\"exported_at\":").await?;
    writer.value(&reader.exported_at()).await?;
    writer.text(",\"project\":").await?;
    writer
        .value(&hierarchy::project(reader.project().clone()))
        .await?;
    for section in Section::ALL {
        writer.text(&format!(",\"{}\":[", section.name())).await?;
        let mut first = true;
        while let Some(batch) = reader.next_page(section).await? {
            write_batch(writer, batch, &mut first).await?;
        }
        writer.text("]").await?;
    }
    writer.text("}").await?;
    Ok(())
}

async fn write_batch(
    writer: &mut JsonChunks,
    batch: ExportBatch,
    first: &mut bool,
) -> Result<(), Halt> {
    match batch {
        ExportBatch::Goals(rows) => {
            writer
                .elements(rows.into_iter().map(hierarchy::goal), first)
                .await
        }
        ExportBatch::Epics(rows) => {
            writer
                .elements(rows.into_iter().map(hierarchy::epic), first)
                .await
        }
        ExportBatch::Tasks(rows) => {
            writer
                .elements(rows.into_iter().map(hierarchy::task), first)
                .await
        }
        ExportBatch::TaskTypes(rows) => {
            writer
                .elements(rows.into_iter().map(hierarchy::task_type), first)
                .await
        }
        ExportBatch::Dependencies(rows) => {
            writer
                .elements(rows.into_iter().map(hierarchy::dependency), first)
                .await
        }
        ExportBatch::Documents(rows) => {
            writer
                .elements(rows.into_iter().map(content::document), first)
                .await
        }
        ExportBatch::DocumentRevisions(rows) => {
            writer
                .elements(rows.into_iter().map(content::document_revision), first)
                .await
        }
        ExportBatch::Sessions(rows) => {
            writer
                .elements(rows.into_iter().map(content::session), first)
                .await
        }
        ExportBatch::Submissions(rows) => {
            writer
                .elements(rows.into_iter().map(content::submission), first)
                .await
        }
        ExportBatch::Reviews(rows) => {
            writer
                .elements(rows.into_iter().map(content::review), first)
                .await
        }
        ExportBatch::Actors(rows) => writer.elements(rows.iter().map(wire_actor), first).await,
        ExportBatch::Events(rows) => {
            writer
                .elements(rows.into_iter().map(work::event), first)
                .await
        }
    }?;
    Ok(())
}
