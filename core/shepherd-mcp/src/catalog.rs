mod inventory;
mod schema;

use std::collections::HashMap;
use std::sync::Arc;

use rmcp::model::{Tool, ToolAnnotations};
use serde_json::Value;

pub use inventory::{
    ClaimTool, DependencyTool, DocumentTool, Effect, Entry, EpicTool, HistoryTool, Op, ProjectTool,
    ReviewTool, TOOLS, TaskTool,
};

/// The served contract; it is JSON despite the extension.
const CONTRACT: &str = include_str!("../../../openapi/shepherd.yaml");

/// One tool: its MCP definition and what dispatch needs to rebuild the REST call.
pub struct ToolDef {
    pub entry: &'static Entry,
    pub tool: Tool,
    /// Argument names that make up the request body.
    pub body: Vec<String>,
}

impl ToolDef {
    pub fn accepts(&self, argument: &str) -> bool {
        self.tool
            .input_schema
            .get("properties")
            .and_then(Value::as_object)
            .is_some_and(|properties| properties.contains_key(argument))
    }
}

/// Every tool, built once at startup from the inventory and the embedded contract.
pub struct Catalog {
    defs: Vec<ToolDef>,
    by_name: HashMap<String, usize>,
}

impl Catalog {
    pub fn load() -> Self {
        let contract: Value = serde_json::from_str(CONTRACT).expect("the contract is JSON");
        Self::from_contract(&contract)
    }

    pub fn from_contract(contract: &Value) -> Self {
        let operations = operations(contract);
        let defs: Vec<ToolDef> = TOOLS
            .iter()
            .map(|entry| {
                let operation = operations
                    .get(entry.operation_id)
                    .unwrap_or_else(|| panic!("{} is not served", entry.operation_id));
                build(contract, entry, operation)
            })
            .collect();
        let by_name = defs
            .iter()
            .enumerate()
            .map(|(at, def)| (def.tool.name.to_string(), at))
            .collect();
        Self { defs, by_name }
    }

    /// In inventory order, so every listing is identical.
    pub fn tools(&self) -> Vec<Tool> {
        self.defs.iter().map(|def| def.tool.clone()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&ToolDef> {
        self.by_name.get(name).map(|&at| &self.defs[at])
    }
}

pub fn tool_name(operation_id: &str) -> String {
    let mut name = String::from("shepherd_");
    for ch in operation_id.chars() {
        if ch.is_ascii_uppercase() {
            name.push('_');
        }
        name.push(ch.to_ascii_lowercase());
    }
    name
}

fn operations(contract: &Value) -> HashMap<&str, &Value> {
    contract["paths"]
        .as_object()
        .into_iter()
        .flat_map(|paths| paths.values())
        .filter_map(Value::as_object)
        .flat_map(|methods| methods.values())
        .filter_map(|operation| Some((operation["operationId"].as_str()?, operation)))
        .collect()
}

fn build(contract: &Value, entry: &'static Entry, operation: &Value) -> ToolDef {
    let input = schema::input(contract, operation);
    let annotations = match entry.effect {
        Effect::Read => ToolAnnotations::new().read_only(true),
        effect => ToolAnnotations::new()
            .read_only(false)
            .destructive(effect == Effect::Destructive)
            // Every mutation takes an idempotency key, and the daemon replays a same-key retry.
            .idempotent(true),
    }
    .open_world(false);
    let mut tool = Tool::new(
        tool_name(entry.operation_id),
        entry.description,
        Arc::new(input.schema),
    )
    .with_annotations(annotations);
    if let Some(summary) = operation["summary"].as_str() {
        tool = tool.with_title(summary);
    }
    ToolDef {
        entry,
        tool,
        body: input.body,
    }
}

#[cfg(test)]
mod tests;
