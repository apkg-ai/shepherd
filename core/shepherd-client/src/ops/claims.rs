use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, ListClaimsQuery, ListWorkQuery, PageQuery, types};

impl Client {
    pub async fn list_work(
        &self,
        project_id: Uuid,
        phase: types::ClaimInputPhase,
        query: &ListWorkQuery,
    ) -> Result<types::PageTask, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/work"),
            query.pairs(phase),
        )
        .await
    }

    pub async fn get_task_context(
        &self,
        project_id: Uuid,
        task_id: Uuid,
    ) -> Result<types::ContextBundle, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/tasks/{task_id}/context"),
            Vec::new(),
        )
        .await
    }

    /// The returned [`types::ClaimGrant::lease_token`] authorizes renew,
    /// release and report via [`CallOptions::lease_token`]; keep it out of logs.
    pub async fn claim_task(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        body: &types::ClaimInput,
        opts: &CallOptions,
    ) -> Result<types::ClaimGrant, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/tasks/{task_id}/claims"),
            body,
            opts,
        )
        .await
    }

    pub async fn list_claims(
        &self,
        project_id: Uuid,
        query: &ListClaimsQuery,
    ) -> Result<types::PageClaim, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/claims"),
            query.pairs(),
        )
        .await
    }

    pub async fn renew_claim(
        &self,
        project_id: Uuid,
        claim_id: Uuid,
        body: &types::RenewInput,
        opts: &CallOptions,
    ) -> Result<types::Claim, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/claims/{claim_id}/renew"),
            body,
            opts,
        )
        .await
    }

    pub async fn release_claim(
        &self,
        project_id: Uuid,
        claim_id: Uuid,
        opts: &CallOptions,
    ) -> Result<types::Claim, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/claims/{claim_id}/release"),
            &types::EmptyInput {},
            opts,
        )
        .await
    }

    pub async fn report_claim(
        &self,
        project_id: Uuid,
        claim_id: Uuid,
        body: &types::ReportInput,
        opts: &CallOptions,
    ) -> Result<types::Session, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/projects/{project_id}/claims/{claim_id}/report"),
            body,
            opts,
        )
        .await
    }

    pub async fn list_task_sessions(
        &self,
        project_id: Uuid,
        task_id: Uuid,
        query: &PageQuery,
    ) -> Result<types::PageSession, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/tasks/{task_id}/sessions"),
            query.pairs(),
        )
        .await
    }

    pub async fn list_epic_learnings(
        &self,
        project_id: Uuid,
        epic_id: Uuid,
        query: &PageQuery,
    ) -> Result<types::PageLearning, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/epics/{epic_id}/learnings"),
            query.pairs(),
        )
        .await
    }
}
