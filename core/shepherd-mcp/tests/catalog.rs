//! The served tool list against the adapter map, the contract's roles and its REST samples.

mod common;

use std::collections::HashMap;

use common::{World, adapter_map, contract, samples};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Measured at 26,841 bytes when the 40 tools landed; growth past this needs a reason.
const TOOLS_LIST_BUDGET: usize = 28 * 1024;

async fn listed() -> (Vec<Value>, usize) {
    let w = World::start().await;
    let agent = w.agent("reader").await;
    let mut mcp = w.mcp(&agent).await;
    let tools = mcp.tools().await;
    let bytes = mcp.transcript.last().unwrap().len();
    assert_eq!(mcp.close().await.code, 0);
    (tools, bytes)
}

/// operationId → operation, across every path and method.
fn operations(contract: &Value) -> HashMap<String, Value> {
    let mut operations = HashMap::new();
    for methods in contract["paths"].as_object().unwrap().values() {
        for operation in methods.as_object().unwrap().values() {
            let id = operation["operationId"].as_str().unwrap().to_string();
            operations.insert(id, operation.clone());
        }
    }
    operations
}

/// tool name → operationId for every adapter-map entry with an MCP tool.
fn mapped() -> Vec<(String, String)> {
    adapter_map()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| {
            let tool = entry["mcp"].as_str()?;
            Some((
                tool.to_string(),
                entry["operation_id"].as_str()?.to_string(),
            ))
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn tools_are_the_adapter_map_mcp_entries() {
    let (tools, _) = listed().await;
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let expected: Vec<String> = mapped().into_iter().map(|(tool, _)| tool).collect();
    assert_eq!(names, expected, "same tools, same order, no extras");
    for tool in &tools {
        let hints = &tool["annotations"];
        assert_eq!(hints["openWorldHint"], false, "{}", tool["name"]);
        if hints["readOnlyHint"] == false {
            assert!(hints["destructiveHint"].is_boolean(), "{}", tool["name"]);
            assert!(hints["idempotentHint"].is_boolean(), "{}", tool["name"]);
        }
        assert!(!tool["description"].as_str().unwrap().is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_tool_serves_a_human_or_public_role() {
    let operations = operations(&contract());
    for (tool, operation_id) in mapped() {
        let role = operations[&operation_id]["x-role"].as_str().unwrap();
        assert!(
            !matches!(role, "human" | "public"),
            "{tool} serves the {role} role"
        );
    }
    let (tools, _) = listed().await;
    let reads = tools
        .iter()
        .filter(|tool| tool["annotations"]["readOnlyHint"] == true)
        .count();
    let readers = mapped()
        .iter()
        .filter(|(_, id)| operations[id]["x-role"] == "reader")
        .count();
    assert_eq!(reads, readers, "every read-only tool is a reader operation");
}

#[tokio::test(flavor = "multi_thread")]
async fn tool_schemas_accept_rest_samples() {
    let operations = operations(&contract());
    let samples: HashMap<String, Value> = samples()
        .as_array()
        .unwrap()
        .iter()
        .map(|sample| {
            (
                sample["operation_id"].as_str().unwrap().to_string(),
                sample.clone(),
            )
        })
        .collect();
    let (tools, _) = listed().await;
    for ((name, operation_id), tool) in mapped().into_iter().zip(&tools) {
        let schema = &tool["inputSchema"];
        let validator = jsonschema_056::options()
            .should_validate_formats(true)
            .build(schema)
            .unwrap_or_else(|err| panic!("{name}: {err}"));
        let arguments = from_sample(&operations[&operation_id], &samples[&operation_id]);
        let errors: Vec<String> = validator
            .iter_errors(&arguments)
            .map(|err| err.to_string())
            .collect();
        assert!(
            errors.is_empty(),
            "{name} refuses its sample {arguments}: {errors:?}"
        );

        for (smuggled, value) in [
            ("lease_token", json!("illustrative-lease-secret")),
            ("actor_id", json!(Uuid::nil())),
            ("Authorization", json!("Bearer x")),
        ] {
            let mut extra = arguments.clone();
            extra[smuggled] = value;
            assert!(!validator.is_valid(&extra), "{name} accepts {smuggled}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tools_list_stays_within_budget() {
    let (_, bytes) = listed().await;
    assert!(
        bytes <= TOOLS_LIST_BUDGET,
        "tools/list is {bytes} bytes, over its {TOOLS_LIST_BUDGET}-byte budget"
    );
}

/// A sample request as tool arguments: path and required query parameters from their schemas,
/// protocol headers as their fields, and the body flattened.
fn from_sample(operation: &Value, sample: &Value) -> Value {
    let mut arguments = Map::new();
    for parameter in operation["parameters"].as_array().into_iter().flatten() {
        let name = parameter["name"].as_str().unwrap();
        let required = parameter["required"] == true;
        match (parameter["in"].as_str().unwrap(), name) {
            ("path", _) => {
                arguments.insert(name.into(), json!(Uuid::from_u128(1)));
            }
            ("query", _) if required => {
                let first = parameter["schema"]["enum"][0].clone();
                assert!(!first.is_null(), "{name} needs a sample value");
                arguments.insert(name.into(), first);
            }
            ("header", "If-Match") if required => {
                let tag = sample["headers"]["If-Match"].as_str().unwrap();
                let revision: u64 = tag.trim_matches('"').parse().unwrap();
                arguments.insert("expected_revision".into(), json!(revision));
            }
            ("header", "Idempotency-Key") if required => {
                arguments.insert(
                    "idempotency_key".into(),
                    sample["headers"]["Idempotency-Key"].clone(),
                );
            }
            _ => {}
        }
    }
    if let Some(body) = sample["request"].as_object() {
        arguments.extend(body.clone());
    }
    Value::Object(arguments)
}
