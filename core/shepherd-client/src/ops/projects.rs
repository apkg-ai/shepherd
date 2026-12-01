use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListGoalsQuery, ListProjectsQuery, types};

impl Client {
    pub async fn list_projects(
        &self,
        query: &ListProjectsQuery,
    ) -> Result<types::PageProject, Error> {
        self.read("/api/v1/projects".into(), query.pairs()).await
    }

    pub async fn create_project(
        &self,
        body: &types::ProjectCreate,
        opts: &CallOptions,
    ) -> Result<types::Project, Error> {
        self.command(Method::POST, "/api/v1/projects".into(), body, opts)
            .await
    }

    pub async fn get_project(&self, project_id: Uuid) -> Result<types::Project, Error> {
        self.read(format!("/api/v1/projects/{project_id}"), Vec::new())
            .await
    }

    pub async fn update_project(
        &self,
        project_id: Uuid,
        body: &types::ProjectPatch,
        opts: &CallOptions,
    ) -> Result<types::Project, Error> {
        self.command(
            Method::PATCH,
            format!("/api/v1/projects/{project_id}"),
            body,
            opts,
        )
        .await
    }

    pub async fn archive_project(
        &self,
        project_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Project, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/archive"),
            body,
            opts,
        )
        .await
    }

    pub async fn list_goals(
        &self,
        project_id: Uuid,
        query: &ListGoalsQuery,
    ) -> Result<types::PageGoal, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/goals"),
            query.pairs(),
        )
        .await
    }

    pub async fn create_goal(
        &self,
        project_id: Uuid,
        body: &types::GoalCreate,
        opts: &CallOptions,
    ) -> Result<types::Goal, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/goals"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_goal(&self, project_id: Uuid, goal_id: Uuid) -> Result<types::Goal, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/goals/{goal_id}"),
            Vec::new(),
        )
        .await
    }

    pub async fn update_goal(
        &self,
        project_id: Uuid,
        goal_id: Uuid,
        body: &types::TextPatch,
        opts: &CallOptions,
    ) -> Result<types::Goal, Error> {
        self.command(
            Method::PATCH,
            format!("/api/v1/projects/{project_id}/goals/{goal_id}"),
            body,
            opts,
        )
        .await
    }

    pub async fn archive_goal(
        &self,
        project_id: Uuid,
        goal_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Goal, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/goals/{goal_id}/archive"),
            body,
            opts,
        )
        .await
    }

    pub async fn get_goal_graph(
        &self,
        project_id: Uuid,
        goal_id: Uuid,
    ) -> Result<types::Graph, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/goals/{goal_id}/graph"),
            Vec::new(),
        )
        .await
    }
}
