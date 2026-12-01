use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListSubmissionsQuery, PageQuery, types};

impl Client {
    pub async fn list_submissions(
        &self,
        project_id: Uuid,
        query: &ListSubmissionsQuery,
    ) -> Result<types::PageSubmission, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/submissions"),
            query.pairs(),
        )
        .await
    }

    pub async fn get_submission(
        &self,
        project_id: Uuid,
        submission_id: Uuid,
    ) -> Result<types::Submission, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/submissions/{submission_id}"),
            Vec::new(),
        )
        .await
    }

    pub async fn withdraw_submission(
        &self,
        project_id: Uuid,
        submission_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Submission, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/submissions/{submission_id}/withdraw"),
            body,
            opts,
        )
        .await
    }

    /// Agent reviewers must supply their lease via [`CallOptions::lease_token`];
    /// human reviewers hold no lease and omit it.
    pub async fn review_submission(
        &self,
        project_id: Uuid,
        submission_id: Uuid,
        body: &types::ReviewInput,
        opts: &CallOptions,
    ) -> Result<types::Review, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/submissions/{submission_id}/reviews"),
            body,
            opts,
        )
        .await
    }

    pub async fn list_submission_reviews(
        &self,
        project_id: Uuid,
        submission_id: Uuid,
        query: &PageQuery,
    ) -> Result<types::PageReview, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/submissions/{submission_id}/reviews"),
            query.pairs(),
        )
        .await
    }
}
