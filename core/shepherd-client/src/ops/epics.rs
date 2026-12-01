use reqwest::Method;
use serde::Serialize;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListEpicsQuery, types};

impl Client {
    pub async fn list_epics(
        &self,
        project_id: Uuid,
        query: &ListEpicsQuery,
    ) -> Result<types::PageEpic, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/epics"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_epic(
        &self,
        project_id: Uuid,
        body: &types::EpicCreate,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/epics"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_epic(&self, project_id: Uuid, epic_id: Uuid) -> Result<types::Epic, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/epics/{epic_id}"),
            Vec::new(),
        )
        .await
    }

    pub async fn update_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        body: &types::TextPatch,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.command(
            Method::PATCH,
            format!("/api/v1/projects/{project_id}/epics/{epic_id}"),
            body,
            opts,
        )
        .await
    }

    pub async fn archive_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.epic_action(project_id, epic_id, "archive", body, opts)
            .await
    }

    pub async fn accept_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.epic_action(project_id, epic_id, "accept", &types::EmptyInput {}, opts)
            .await
    }

    pub async fn block_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.epic_action(project_id, epic_id, "block", body, opts)
            .await
    }

    pub async fn unblock_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.epic_action(project_id, epic_id, "unblock", &types::EmptyInput {}, opts)
            .await
    }

    pub async fn cancel_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.epic_action(project_id, epic_id, "cancel", body, opts)
            .await
    }

    pub async fn complete_epic(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.epic_action(project_id, epic_id, "complete", body, opts)
            .await
    }

    async fn epic_action<B: Serialize>(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        action: &str,
        body: &B,
        opts: &CallOptions,
    ) -> Result<types::Epic, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/epics/{epic_id}/{action}"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_epic_graph(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
    ) -> Result<types::Graph, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/epics/{epic_id}/graph"),
            Vec::new(),
        )
        .await
    }
}
