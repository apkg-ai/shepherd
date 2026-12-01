use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListDocumentsQuery, PageQuery, types};

impl Client {
    pub async fn list_documents(
        &self,
        project_id: Uuid,
        query: &ListDocumentsQuery,
    ) -> Result<types::PageDocument, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/documents"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_document(
        &self,
        project_id: Uuid,
        body: &types::DocumentCreate,
        opts: &CallOptions,
    ) -> Result<types::Document, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/documents"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_document(
        &self,
        project_id: Uuid,
        document_id: Uuid,
    ) -> Result<types::Document, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/documents/{document_id}"),
            Vec::new(),
        )
        .await
    }

    pub async fn list_document_revisions(
        &self,
        project_id: Uuid,
        document_id: Uuid,
        query: &PageQuery,
    ) -> Result<types::PageDocumentRevision, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/documents/{document_id}/revisions"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_document_revision(
        &self,
        project_id: Uuid,
        document_id: Uuid,
        body: &types::RevisionCreate,
        opts: &CallOptions,
    ) -> Result<types::DocumentRevision, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/documents/{document_id}/revisions"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_document_revision(
        &self,
        project_id: Uuid,
        revision_id: Uuid,
    ) -> Result<types::DocumentRevision, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/document-revisions/{revision_id}"),
            Vec::new(),
        )
        .await
    }

    pub async fn select_task_plan(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::SelectPlanInput,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/tasks/{task_id}/plan"),
            body,
            opts,
        )
        .await
    }
}
