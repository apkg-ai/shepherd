//! Tool input schemas, derived from the served contract so their types, enums and bounds are the REST ones.

use serde_json::{Map, Value, json};

/// Schemas nest a few levels; deeper means a recursive `$ref` the flattening cannot express.
const MAX_DEPTH: usize = 16;

/// A tool's input schema plus the argument names that make up its request body.
pub struct Input {
    pub schema: Map<String, Value>,
    pub body: Vec<String>,
}

/// One flat argument object: path and query parameters, body fields, and the protocol headers
/// an agent supplies (`expected_revision` for If-Match, `idempotency_key`). A lease-bearing
/// operation also requires the `claim_id` that names whose held lease to send.
pub fn input(contract: &Value, operation: &Value) -> Input {
    let mut args = Args::default();
    let mut leased = false;
    for parameter in operation["parameters"].as_array().into_iter().flatten() {
        let name = parameter["name"].as_str().expect("parameters are named");
        let required = parameter["required"].as_bool().unwrap_or(false);
        let schema = shape(contract, &parameter["schema"], 0);
        match (parameter["in"].as_str(), name) {
            (Some("path"), _) => args.add(name, schema, true),
            (Some("query"), _) => args.add(name, schema, required),
            (Some("header"), "If-Match") if required => args.add(
                "expected_revision",
                json!({ "type": "integer", "minimum": 1 }),
                true,
            ),
            (Some("header"), "Idempotency-Key") if required => {
                args.add("idempotency_key", schema, true)
            }
            (Some("header"), "X-Lease-Token") => leased = true,
            _ => {}
        }
    }

    let mut body = Vec::new();
    let content = &operation["requestBody"]["content"]["application/json"]["schema"];
    if !content.is_null() {
        let request = shape(contract, content, 0);
        let required: Vec<&str> = request["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for (name, schema) in request["properties"].as_object().into_iter().flatten() {
            args.add(name, schema.clone(), required.contains(&name.as_str()));
            body.push(name.clone());
        }
    }

    if leased {
        assert!(
            args.properties.contains_key("claim_id"),
            "a lease-bearing operation names its claim"
        );
        if !args.required.iter().any(|name| name == "claim_id") {
            args.required.push("claim_id".into());
        }
    }
    Input {
        schema: args.into_schema(),
        body,
    }
}

#[derive(Default)]
struct Args {
    properties: Map<String, Value>,
    required: Vec<String>,
}

impl Args {
    fn add(&mut self, name: &str, schema: Value, required: bool) {
        let previous = self.properties.insert(name.to_owned(), schema);
        assert!(previous.is_none(), "argument `{name}` is defined twice");
        if required {
            self.required.push(name.to_owned());
        }
    }

    fn into_schema(self) -> Map<String, Value> {
        let mut schema = Map::new();
        schema.insert("type".into(), "object".into());
        schema.insert("properties".into(), Value::Object(self.properties));
        if !self.required.is_empty() {
            schema.insert("required".into(), self.required.into());
        }
        schema.insert("additionalProperties".into(), false.into());
        schema
    }
}

/// Inlines `$ref`s (some clients cannot follow them) and drops the contract's prose keywords,
/// which only point readers at plan/ and would cost every agent context tokens.
fn shape(contract: &Value, node: &Value, depth: usize) -> Value {
    assert!(depth < MAX_DEPTH, "schema nests too deep: recursive $ref?");
    let Value::Object(map) = node else {
        return node.clone();
    };
    if let Some(target) = map.get("$ref").and_then(Value::as_str) {
        let pointer = target
            .strip_prefix('#')
            .expect("contract references are local");
        let resolved = contract
            .pointer(pointer)
            .unwrap_or_else(|| panic!("dangling reference {target}"));
        return shape(contract, resolved, depth + 1);
    }
    let mut out = Map::new();
    for (key, value) in map {
        let value = match key.as_str() {
            "description" | "example" | "examples" => continue,
            "properties" => Value::Object(
                value
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(name, schema)| (name.clone(), shape(contract, schema, depth + 1)))
                    .collect(),
            ),
            "items" | "additionalProperties" => shape(contract, value, depth + 1),
            _ => value.clone(),
        };
        out.insert(key.clone(), value);
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests;
