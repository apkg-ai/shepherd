use std::collections::BTreeSet;

use serde_json::Value;

/// In the adapter map but not served until #97 restores portability.
pub const DEFERRED: [&str; 2] = ["exportProject", "importProject"];

/// The served contract; the `.yaml` file is written as JSON.
pub fn spec() -> Value {
    read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../openapi/shepherd.yaml"
    ))
}

pub fn adapter_map() -> Value {
    read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plan/contracts/adapter-map.json"
    ))
}

pub fn operations(spec: &Value) -> Vec<&Value> {
    spec["paths"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|item| item.as_object().unwrap().values())
        .collect()
}

pub fn served() -> BTreeSet<String> {
    operations(&spec())
        .into_iter()
        .map(|op| op["operationId"].as_str().unwrap().to_string())
        .collect()
}

fn read(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
