use clap::Subcommand;
use shepherd_client::types::{DocumentKind, DocumentOwnerKind};
use shepherd_client::{ListDocumentsQuery, PageQuery};
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Page, wire};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum DocumentOps {
    /// List documents, optionally for one owner or kind.
    #[command(name = "listDocuments")]
    ListDocuments {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long, value_parser = wire::<DocumentOwnerKind>)]
        owner_kind: Option<DocumentOwnerKind>,
        #[arg(long)]
        owner_id: Option<Uuid>,
        #[arg(long, value_parser = wire::<DocumentKind>)]
        kind: Option<DocumentKind>,
    },
    /// Create a document with its first revision.
    #[command(name = "createDocument")]
    CreateDocument {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Show a document.
    #[command(name = "getDocument")]
    GetDocument {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        document_id: Uuid,
    },
    /// List a document's revisions.
    #[command(name = "listDocumentRevisions")]
    ListDocumentRevisions {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        document_id: Uuid,
        #[command(flatten)]
        page: Page,
    },
    /// Append a revision; reviewed revisions stay immutable.
    #[command(name = "createDocumentRevision")]
    CreateDocumentRevision {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        document_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Show one document revision.
    #[command(name = "getDocumentRevision")]
    GetDocumentRevision {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        revision_id: Uuid,
    },
    /// Select a plan revision for a task.
    #[command(name = "selectTaskPlan")]
    SelectTaskPlan {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        task_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
}

impl DocumentOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListDocuments {
                project_id,
                page,
                owner_kind,
                owner_id,
                kind,
            } => Reply::of(
                client
                    .list_documents(
                        project_id,
                        &ListDocumentsQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            owner_kind,
                            owner_id,
                            kind,
                        },
                    )
                    .await?,
            ),
            Self::CreateDocument {
                project_id,
                body,
                keyed,
            } => Reply::of(
                client
                    .create_document(project_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
            Self::GetDocument {
                project_id,
                document_id,
            } => Reply::of(client.get_document(project_id, document_id).await?),
            Self::ListDocumentRevisions {
                project_id,
                document_id,
                page,
            } => Reply::of(
                client
                    .list_document_revisions(
                        project_id,
                        document_id,
                        &PageQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                        },
                    )
                    .await?,
            ),
            Self::CreateDocumentRevision {
                project_id,
                document_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .create_document_revision(
                        project_id,
                        document_id,
                        &body.read()?,
                        &guarded.opts(),
                    )
                    .await?,
            ),
            Self::GetDocumentRevision {
                project_id,
                revision_id,
            } => Reply::of(
                client
                    .get_document_revision(project_id, revision_id)
                    .await?,
            ),
            Self::SelectTaskPlan {
                project_id,
                task_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .select_task_plan(project_id, task_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
        }
    }
}
