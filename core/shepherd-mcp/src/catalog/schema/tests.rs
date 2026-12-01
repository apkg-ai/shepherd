use serde_json::{Value, json};

use super::input;

fn contract() -> Value {
    json!({
        "components": {
            "schemas": {
                "Id": { "type": "string", "format": "uuid", "description": "prose" },
                "Link": {
                    "type": "object",
                    "properties": { "url": { "type": "string", "maxLength": 2048 } },
                    "additionalProperties": false,
                },
                "Input": {
                    "type": "object",
                    "description": "prose",
                    "properties": {
                        "claim_id": { "$ref": "#/components/schemas/Id" },
                        "links": { "type": "array", "items": { "$ref": "#/components/schemas/Link" } },
                        "notes": { "type": "string", "example": "x" },
                    },
                    "required": ["links"],
                    "additionalProperties": false,
                },
                "Loop": { "type": "object", "properties": { "next": { "$ref": "#/components/schemas/Loop" } } },
            },
        },
    })
}

fn operation(parameters: Value, body: Option<&str>) -> Value {
    let mut operation = json!({ "parameters": parameters });
    if let Some(schema) = body {
        operation["requestBody"] =
            json!({ "content": { "application/json": { "schema": { "$ref": schema } } } });
    }
    operation
}

fn param(name: &str, location: &str, required: bool) -> Value {
    json!({ "name": name, "in": location, "required": required, "schema": { "$ref": "#/components/schemas/Id" } })
}

#[test]
fn parameters_become_arguments_and_protocol_headers_become_fields() {
    let op = operation(
        json!([
            param("project_id", "path", true),
            param("cursor", "query", false),
            param("phase", "query", true),
            param("If-Match", "header", true),
            param("Idempotency-Key", "header", true),
            param("X-Request-Id", "header", false),
        ]),
        None,
    );
    let shaped = input(&contract(), &op);
    let schema = Value::Object(shaped.schema);
    assert_eq!(
        schema["required"],
        json!([
            "project_id",
            "phase",
            "expected_revision",
            "idempotency_key"
        ])
    );
    assert_eq!(
        schema["properties"]["expected_revision"],
        json!({ "type": "integer", "minimum": 1 })
    );
    assert_eq!(
        schema["properties"]["project_id"],
        json!({ "type": "string", "format": "uuid" })
    );
    assert!(schema["properties"].get("X-Request-Id").is_none());
    assert_eq!(schema["additionalProperties"], false);
    assert!(shaped.body.is_empty());
}

#[test]
fn optional_protocol_headers_are_not_arguments() {
    let op = operation(json!([param("If-Match", "header", false)]), None);
    let schema = Value::Object(input(&contract(), &op).schema);
    assert_eq!(schema["properties"], json!({}));
    assert!(schema.get("required").is_none());
}

#[test]
fn body_fields_flatten_with_references_inlined_and_prose_dropped() {
    let op = operation(
        json!([param("project_id", "path", true)]),
        Some("#/components/schemas/Input"),
    );
    let shaped = input(&contract(), &op);
    let schema = Value::Object(shaped.schema);
    assert_eq!(shaped.body, ["claim_id", "links", "notes"]);
    assert_eq!(schema["required"], json!(["project_id", "links"]));
    assert_eq!(
        schema["properties"]["links"]["items"],
        json!({
            "type": "object",
            "properties": { "url": { "type": "string", "maxLength": 2048 } },
            "additionalProperties": false,
        })
    );
    assert_eq!(schema["properties"]["notes"], json!({ "type": "string" }));
}

#[test]
fn a_leased_operation_requires_its_claim_handle() {
    let op = operation(
        json!([param("X-Lease-Token", "header", true)]),
        Some("#/components/schemas/Input"),
    );
    let schema = Value::Object(input(&contract(), &op).schema);
    assert_eq!(schema["required"], json!(["links", "claim_id"]));
    assert!(schema["properties"].get("X-Lease-Token").is_none());
}

#[test]
#[should_panic(expected = "names its claim")]
fn a_leased_operation_without_a_claim_handle_is_refused() {
    let op = operation(json!([param("X-Lease-Token", "header", true)]), None);
    input(&contract(), &op);
}

#[test]
#[should_panic(expected = "defined twice")]
fn a_body_field_shadowing_a_parameter_is_refused() {
    let op = operation(
        json!([param("claim_id", "path", true)]),
        Some("#/components/schemas/Input"),
    );
    input(&contract(), &op);
}

#[test]
#[should_panic(expected = "recursive $ref")]
fn a_recursive_reference_is_refused() {
    let op = operation(json!([]), Some("#/components/schemas/Loop"));
    input(&contract(), &op);
}
