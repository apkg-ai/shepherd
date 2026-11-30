use reqwest::Method;
use serde::Serialize;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListTasksQuery, types};

impl Client {
    pub async fn list_tasks(
        &self,
        project_id: Uuid,
        query: &ListTasksQuery,
    ) -> Result<types::PageTask, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/tasks"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_task(
        &self,
        project_id: Uuid,
        body: &types::TaskCreate,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/tasks"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_task(&self, project_id: Uuid, task_id: Uuid) -> Result<types::Task, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/tasks/{task_id}"),
            Vec::new(),
        )
        .await
    }

    pub async fn update_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::TaskPatch,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.command(
            Method::PATCH,
            format!("/api/v1/projects/{project_id}/tasks/{task_id}"),
            body,
            opts,
        )
        .await
    }

    pub async fn archive_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.task_action(project_id, task_id, "archive", body, opts)
            .await
    }

    pub async fn accept_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.task_action(project_id, task_id, "accept", &types::EmptyInput {}, opts)
            .await
    }

    pub async fn block_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.task_action(project_id, task_id, "block", body, opts)
            .await
    }

    pub async fn unblock_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.task_action(project_id, task_id, "unblock", &types::EmptyInput {}, opts)
            .await
    }

    pub async fn cancel_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.task_action(project_id, task_id, "cancel", body, opts)
            .await
    }

    pub async fn waive_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.task_action(project_id, task_id, "waive", body, opts)
            .await
    }

    async fn task_action<B: Serialize>(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        action: &str,
        body: &B,
        opts: &CallOptions,
    ) -> Result<types::Task, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/tasks/{task_id}/{action}"),
            body,
            opts,
        )
        .await
    }
}
