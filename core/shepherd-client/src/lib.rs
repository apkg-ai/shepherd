#![forbid(unsafe_code)]

pub mod error;
mod ops;
mod query;
mod secrets;
mod sse;
pub mod streaming;
pub mod strict;
pub mod transport;

// Generated style lints by design; `secrets` shadows the credential-bearing types.
#[allow(clippy::collapsible_if, clippy::double_must_use, dead_code)]
mod generated;

use std::path::Path;

use reqwest::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use error::Error;

/// Contract wire types; the credential-bearing ones redact their secret in Debug.
pub mod types {
    pub use crate::generated::types::*;
    // Explicit imports shadow the generated glob's versions of these names.
    pub use crate::secrets::{AgentToken, BrowserSession, ClaimGrant, SessionLogin};
}
pub use query::{
    ListClaimsQuery, ListDependenciesQuery, ListDocumentsQuery, ListEpicsQuery, ListGoalsQuery,
    ListHistoryQuery, ListProjectsQuery, ListSubmissionsQuery, ListTaskTypesQuery, ListTasksQuery,
    ListWorkQuery, PageQuery,
};
pub use streaming::{EventStream, EventStreamItem};
pub use transport::{CallOptions, DEFAULT_BASE_URL, Secret, load_token_file, read_private_file};

use query::Pair;
use transport::{OpKind, Transport};

/// Typed client for the shepherd daemon REST contract (`openapi/shepherd.yaml`).
///
/// One method per operationId. The client never generates Idempotency-Key,
/// If-Match or lease values — callers supply them via [`CallOptions`], and
/// retries reuse them verbatim. exportProject/importProject are absent from
/// the implemented contract (issue #97) and therefore from this client.
#[derive(Debug, Clone)]
pub struct Client {
    transport: Transport,
}

impl Client {
    pub fn new(base_url: &str, token: Secret) -> Result<Self, Error> {
        Ok(Self {
            transport: Transport::new(base_url, token)?,
        })
    }

    pub fn from_token_file(base_url: &str, token_file: &Path) -> Result<Self, Error> {
        Self::new(base_url, load_token_file(token_file)?)
    }

    async fn read<T: DeserializeOwned>(&self, path: String, query: Vec<Pair>) -> Result<T, Error> {
        self.transport
            .request::<T, ()>(
                Method::GET,
                &path,
                &query,
                None,
                &CallOptions::new(),
                OpKind::Read,
            )
            .await
    }

    async fn command<T, B>(
        &self,
        method: Method,
        path: String,
        body: &B,
        opts: &CallOptions,
    ) -> Result<T, Error>
    where
        T: DeserializeOwned,
        B: Serialize,
    {
        self.transport
            .request(method, &path, &[], Some(body), opts, OpKind::Mutation)
            .await
    }

    async fn command_bodyless<T: DeserializeOwned>(
        &self,
        method: Method,
        path: String,
        opts: &CallOptions,
    ) -> Result<T, Error> {
        self.transport
            .request::<T, ()>(method, &path, &[], None, opts, OpKind::Mutation)
            .await
    }
}
