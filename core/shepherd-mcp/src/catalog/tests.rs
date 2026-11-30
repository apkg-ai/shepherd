use std::collections::HashSet;

use serde_json::{Value, json};

use super::{Catalog, Effect, TOOLS, tool_name};

fn walk<'a>(node: &'a Value, keys: &mut Vec<&'a str>) {
    match node {
        Value::Object(map) => {
            for (key, value) in map {
                keys.push(key);
                walk(value, keys);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| walk(item, keys)),
        _ => {}
    }
}

#[test]
fn names_are_prefixed_snake_case() {
    assert_eq!(tool_name("listWork"), "shepherd_list_work");
    assert_eq!(
        tool_name("createDocumentRevision"),
        "shepherd_create_document_revision"
    );
    assert_eq!(tool_name("getTask"), "shepherd_get_task");
}

#[test]
fn every_inventory_entry_becomes_one_tool_in_order() {
    let catalog = Catalog::load();
    let names: Vec<String> = catalog
        .tools()
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    let expected: Vec<String> = TOOLS.iter().map(|e| tool_name(e.operation_id)).collect();
    assert_eq!(names, expected);
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), TOOLS.len());
    for name in &names {
        assert!(
            name.len() <= 64,
            "{name} exceeds the 64-character tool name limit"
        );
        assert_eq!(catalog.get(name).unwrap().tool.name, name.as_str());
    }
    assert!(catalog.get("shepherd_accept_task").is_none());
}

#[test]
fn annotations_state_every_hint_a_client_would_otherwise_default() {
    for def in Catalog::load().defs {
        let hints = def.tool.annotations.as_ref().expect("annotated");
        let name = &def.tool.name;
        assert_eq!(hints.open_world_hint, Some(false), "{name}");
        assert!(def.tool.title.is_some(), "{name} has the contract summary");
        match def.entry.effect {
            Effect::Read => assert_eq!(hints.read_only_hint, Some(true), "{name}"),
            effect => {
                assert_eq!(hints.read_only_hint, Some(false), "{name}");
                assert_eq!(
                    hints.destructive_hint,
                    Some(effect == Effect::Destructive),
                    "{name}"
                );
                assert_eq!(hints.idempotent_hint, Some(def.entry.replays), "{name}");
            }
        }
    }
}

#[test]
fn mutations_take_a_key_and_reads_never_do() {
    for def in Catalog::load().defs {
        let name = &def.tool.name;
        let required = def
            .tool
            .input_schema
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let keyed = required.contains(&json!("idempotency_key"));
        assert_eq!(keyed, def.entry.effect != Effect::Read, "{name}");
    }
}

#[test]
fn leased_tools_require_a_claim_handle_and_never_a_token() {
    let catalog = Catalog::load();
    for name in [
        "shepherd_renew_claim",
        "shepherd_release_claim",
        "shepherd_report_claim",
        "shepherd_review_submission",
    ] {
        let required = &catalog.get(name).unwrap().tool.input_schema["required"];
        assert!(
            required.as_array().unwrap().contains(&json!("claim_id")),
            "{name}"
        );
    }
    for def in &catalog.defs {
        let schema = Value::Object((*def.tool.input_schema).clone());
        let mut keys = Vec::new();
        walk(&schema, &mut keys);
        for key in keys {
            let key = key.to_ascii_lowercase();
            assert!(
                !key.contains("token") && !key.contains("secret") && key != "authorization",
                "{} exposes `{key}`",
                def.tool.name
            );
        }
    }
}

#[test]
fn schemas_are_closed_inlined_and_free_of_prose() {
    for def in Catalog::load().defs {
        let schema = Value::Object((*def.tool.input_schema).clone());
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false, "{}", def.tool.name);
        let mut keys = Vec::new();
        walk(&schema["properties"], &mut keys);
        for banned in ["$ref", "example", "examples"] {
            assert!(!keys.contains(&banned), "{} keeps {banned}", def.tool.name);
        }
        for body in &def.body {
            assert!(
                def.accepts(body),
                "{} lists body field {body}",
                def.tool.name
            );
        }
    }
}

#[test]
fn body_fields_keep_their_rest_bounds() {
    let catalog = Catalog::load();
    let report = &catalog.get("shepherd_report_claim").unwrap().tool;
    let outcome = &report.input_schema["properties"]["outcome"];
    assert!(
        outcome["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("succeeded"))
    );
    let create = &catalog.get("shepherd_create_document").unwrap();
    assert!(create.body.contains(&"body".to_string()));
    let title = &create.tool.input_schema["properties"]["title"];
    assert!(title["maxLength"].is_u64(), "{title}");
    let list = &catalog.get("shepherd_list_work").unwrap().tool.input_schema;
    assert!(
        list["required"]
            .as_array()
            .unwrap()
            .contains(&json!("phase"))
    );
    assert!(
        !list["required"]
            .as_array()
            .unwrap()
            .contains(&json!("cursor"))
    );
}

#[test]
fn the_tool_list_stays_within_its_context_budget() {
    let size = serde_json::to_vec(&Catalog::load().tools()).unwrap().len();
    assert!(size < 48 * 1024, "tools/list grew to {size} bytes");
}
