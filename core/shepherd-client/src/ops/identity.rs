use reqwest::Method;
use uuid::Uuid;

use crate::{CallOptions, Client, Error, PageQuery, types};

impl Client {
    pub async fn get_health(&self) -> Result<types::Health, Error> {
        self.read("/health".into(), Vec::new()).await
    }

    pub async fn get_principal(&self) -> Result<types::Actor, Error> {
        self.read("/api/v1/principal".into(), Vec::new()).await
    }

    pub async fn create_browser_session(
        &self,
        body: &types::SessionLogin,
    ) -> Result<types::BrowserSession, Error> {
        self.command(
            Method::POST,
            "/api/v1/session".into(),
            body,
            &CallOptions::new(),
        )
        .await
    }

    pub async fn get_browser_session(&self) -> Result<types::BrowserSession, Error> {
        self.read("/api/v1/session".into(), Vec::new()).await
    }

    pub async fn delete_browser_session(&self) -> Result<types::Ack, Error> {
        self.command_bodyless(
            Method::DELETE,
            "/api/v1/session".into(),
            &CallOptions::new(),
        )
        .await
    }

    pub async fn list_agents(&self, query: &PageQuery) -> Result<types::PageActor, Error> {
        self.read("/api/v1/agents".into(), query.pairs()).await
    }

    /// One-time token issuance; never idempotency-keyed, never retried.
    pub async fn create_agent(
        &self,
        body: &types::AgentCreate,
    ) -> Result<types::AgentToken, Error> {
        self.command(
            Method::POST,
            "/api/v1/agents".into(),
            body,
            &CallOptions::new(),
        )
        .await
    }

    pub async fn revoke_agent(
        &self,
        agent_id: Uuid,
        body: &types::ReasonInput,
        opts: &CallOptions,
    ) -> Result<types::Ack, Error> {
        self.command(
            Method::POST,
            format!("/api/v1/agents/{agent_id}/revoke"),
            body,
            opts,
        )
        .await
    }
}
