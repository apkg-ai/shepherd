use serde_json::{Value, json};

use super::*;

#[test]
fn canonical_request_hash_ignores_json_key_order() {
    let a: Value = serde_json::from_str(r#"{"b":1,"a":{"y":2,"x":3}}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{"a":{"x":3,"y":2},"b":1}"#).unwrap();
    assert_eq!(
        canonical_request_hash("POST", "/api/v1/agents", &a),
        canonical_request_hash("POST", "/api/v1/agents", &b)
    );
    assert_ne!(
        canonical_request_hash("POST", "/api/v1/agents", &a),
        canonical_request_hash("POST", "/api/v1/agents/other", &a)
    );
    assert_ne!(
        canonical_request_hash("POST", "/api/v1/agents", &a),
        canonical_request_hash("DELETE", "/api/v1/agents", &a)
    );
}

// Feeds a parsed document member by member, in the order its text lists them.
fn streamed(text: &str) -> String {
    let document: serde_json::Map<String, Value> = serde_json::from_str(text).unwrap();
    let mut hash = StreamingRequestHash::new("POST", "/api/v1/imports");
    for (member, value) in &document {
        match value {
            Value::Array(items) => {
                hash.array(member);
                for item in items {
                    hash.element(member, item);
                }
            }
            other => hash.value(member, other),
        }
    }
    hash.finish()
}

#[test]
fn streaming_hash_ignores_whitespace_and_key_order() {
    let compact =
        r#"{"version":"2.0.0","goals":[{"id":1,"t":"a"},{"id":2}],"project":{"a":1,"b":2}}"#;
    let reordered = r#"{
        "project": { "b": 2, "a": 1 },
        "goals": [ { "t": "a", "id": 1 }, { "id": 2 } ],
        "version": "2.0.0"
    }"#;
    assert_eq!(streamed(compact), streamed(reordered));
}

#[test]
fn streaming_hash_changes_with_any_parsed_value() {
    let base = streamed(r#"{"goals":[{"id":1},{"id":2}],"tasks":[]}"#);
    let variants = [
        r#"{"goals":[{"id":2},{"id":1}],"tasks":[]}"#,
        r#"{"goals":[{"id":1}],"tasks":[{"id":2}]}"#,
        r#"{"goals":[{"id":1},{"id":2}]}"#,
        r#"{"goals":[{"id":1},{"id":2}],"tasks":{}}"#,
        r#"{"goals":[{"id":1},{"id":3}],"tasks":[]}"#,
        r#"{"epics":[{"id":1},{"id":2}],"tasks":[]}"#,
    ];
    for variant in variants {
        assert_ne!(base, streamed(variant), "{variant}");
    }
}

#[test]
fn streaming_hash_binds_method_and_path() {
    let mut hash = StreamingRequestHash::new("POST", "/api/v1/imports");
    hash.value("version", &json!("2.0.0"));
    let mut other_path = StreamingRequestHash::new("POST", "/api/v1/other");
    other_path.value("version", &json!("2.0.0"));
    assert_ne!(hash.finish(), other_path.finish());
}
