use serde_json::Value;
use shepherd_client::types::{DocumentCreate, RevisionCreate, SelectPlanInput};
use shepherd_client::{Client, ListDocumentsQuery};

use super::json;
use crate::args::Args;
use crate::catalog::DocumentTool;
use crate::result::Failure;

pub async fn call(op: DocumentTool, client: &Client, args: &Args<'_>) -> Result<Value, Failure> {
    let project_id = args.get("project_id")?;
    Ok(match op {
        DocumentTool::ListDocuments => {
            let query = ListDocumentsQuery {
                cursor: args.opt("cursor")?,
                limit: args.opt("limit")?,
                owner_kind: args.opt("owner_kind")?,
                owner_id: args.opt("owner_id")?,
                kind: args.opt("kind")?,
            };
            json(client.list_documents(project_id, &query).await?)
        }
        DocumentTool::CreateDocument => {
            let body: DocumentCreate = args.body()?;
            json(
                client
                    .create_document(project_id, &body, &args.keyed()?)
                    .await?,
            )
        }
        DocumentTool::GetDocument => json(
            client
                .get_document(project_id, args.get("document_id")?)
                .await?,
        ),
        DocumentTool::ListDocumentRevisions => json(
            client
                .list_document_revisions(project_id, args.get("document_id")?, &args.page()?)
                .await?,
        ),
        DocumentTool::CreateDocumentRevision => {
            let body: RevisionCreate = args.body()?;
            let document_id = args.get("document_id")?;
            json(
                client
                    .create_document_revision(project_id, document_id, &body, &args.guarded()?)
                    .await?,
            )
        }
        DocumentTool::GetDocumentRevision => json(
            client
                .get_document_revision(project_id, args.get("revision_id")?)
                .await?,
        ),
        DocumentTool::SelectTaskPlan => {
            let body: SelectPlanInput = args.body()?;
            let task_id = args.get("task_id")?;
            json(
                client
                    .select_task_plan(project_id, task_id, &body, &args.guarded()?)
                    .await?,
            )
        }
    })
}
