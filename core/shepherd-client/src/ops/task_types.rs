use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListTaskTypesQuery, types};

impl Client {
    pub async fn list_task_types(
        &self,
        project_id: Uuid,
        query: &ListTaskTypesQuery,
    ) -> Result<types::PageTaskType, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/task-types"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_task_type(
        &self,
        project_id: Uuid,
        body: &types::TaskTypeCreate,
        opts: &CallOptions,
    ) -> Result<types::TaskType, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/task-types"),
            body,
            opts,
        )
        .await
    }

    pub async fn update_task_type(
        &self,
        project_id: Uuid,
        type_id: Uuid,
        body: &types::TaskTypePatch,
        opts: &CallOptions,
    ) -> Result<types::TaskType, Error> {
        self.command(
            Method::PATCH,
            format!("/api/v1/projects/{project_id}/task-types/{type_id}"),
            body,
            opts,
        )
        .await
    }
}
