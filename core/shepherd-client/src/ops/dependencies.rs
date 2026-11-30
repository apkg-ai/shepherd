use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListDependenciesQuery, types};

impl Client {
    pub async fn list_dependencies(
        &self,
        project_id: Uuid,
        query: &ListDependenciesQuery,
    ) -> Result<types::PageDependency, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/dependencies"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_dependency(
        &self,
        project_id: Uuid,
        body: &types::DependencyCreate,
        opts: &CallOptions,
    ) -> Result<types::Dependency, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/dependencies"),
            body,
            opts,
        )
        .await
    }

    pub async fn delete_dependency(
        &self,
        project_id: Uuid,
        dependency_id: Uuid,
        opts: &CallOptions,
    ) -> Result<types::Ack, Error> {
        self.command_bodyless(
            Method::DELETE,
            format!("/api/v1/projects/{project_id}/dependencies/{dependency_id}"),
            opts,
        )
        .await
    }
}
