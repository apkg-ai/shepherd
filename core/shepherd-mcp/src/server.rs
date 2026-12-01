use std::sync::Arc;

use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, Implementation,
    JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use shepherd_client::Client;
use tokio::sync::Semaphore;

use crate::args::Args;
use crate::catalog::{Catalog, ToolDef};
use crate::leases::Leases;
use crate::{dispatch, result};

/// In-flight daemon calls per process; the spec asks servers to rate-limit tool calls.
const MAX_IN_FLIGHT: usize = 8;

/// The tool list only changes with the binary, which restarts the server.
const TOOLS_TTL_MS: u64 = 24 * 60 * 60 * 1000;

const INSTRUCTIONS: &str = "shepherd stores the state of long, multi-session work; it never runs work for you. You act as the agent this server's token names: owner decisions (accept, cancel, unblock, waive, archive, policy) are not available here.
Work loop: 1. shepherd_list_work with project_id and phase (plan, execute or review); an empty list means nothing is eligible, not that a gate may be bypassed. 2. shepherd_get_task and shepherd_get_task_context; note the task revision. 3. shepherd_claim_task with expected_revision set to that revision. This server keeps the lease; later calls name the claim by claim_id. 4. While working, shepherd_renew_claim every ttl_seconds/3 (100 s for the default 300). 5. Save plans and findings with shepherd_create_document or shepherd_create_document_revision. 6. End with shepherd_report_claim, or give the claim back with shepherd_release_claim.
Every change takes an idempotency_key: a fresh UUID for each intent. When a result says unknown_outcome, follow its detail; retry a keyed call with the same idempotency_key and arguments, never a new key. Errors carry the daemon's Problem: read code and detail before acting again.";

#[derive(Clone)]
pub struct Shepherd(Arc<State>);

struct State {
    client: Client,
    catalog: Catalog,
    leases: Leases,
    permits: Semaphore,
}

impl Shepherd {
    pub fn new(client: Client, catalog: Catalog) -> Self {
        Self(Arc::new(State {
            client,
            catalog,
            leases: Leases::default(),
            permits: Semaphore::new(MAX_IN_FLIGHT),
        }))
    }

    async fn execute(&self, def: &ToolDef, arguments: Option<JsonObject>) -> CallToolResult {
        let state = &self.0;
        let outcome = async {
            let args = Args::new(def, arguments)?;
            let _permit = state
                .permits
                .acquire()
                .await
                .expect("the semaphore is never closed");
            dispatch::call(def.entry.op, &state.client, &state.leases, &args).await
        }
        .await;
        match outcome {
            Ok(response) => result::success(response),
            Err(failure) => result::failure(failure, def.entry),
        }
    }
}

impl ServerHandler for Shepherd {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "shepherd-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult {
            tools: self.0.catalog.tools(),
            ttl_ms: Some(TOOLS_TTL_MS),
            cache_scope: Some(CacheScope::Public),
            ..ListToolsResult::default()
        })
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.0.catalog.get(name).map(|def| def.tool.clone())
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(def) = self.0.catalog.get(&request.name) else {
            return Err(ErrorData::invalid_params(
                format!("unknown tool `{}`", request.name),
                None,
            ));
        };
        tokio::select! {
            // Dropping the call aborts its HTTP request; the SDK sends nothing for a cancelled id.
            () = context.ct.cancelled() => Err(ErrorData::internal_error("cancelled", None)),
            result = self.execute(def, request.arguments) => Ok(result.into()),
        }
    }
}
