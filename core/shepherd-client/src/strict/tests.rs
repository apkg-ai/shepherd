use serde_json::json;

use super::*;
use crate::types::{ProjectCreate, ReportInput};

#[test]
fn bodies_parse_into_the_typed_request() {
    let body: ProjectCreate = from_str(r#"{"name":"P"}"#).unwrap();
    assert_eq!(body.name, "P");
}

#[test]
fn keys_the_typed_request_would_drop_are_refused_with_their_path() {
    let err = from_str::<ProjectCreate>(r#"{"name":"P","nmae":"x","labels":[1]}"#).unwrap_err();
    assert!(err.contains("`nmae`") && err.contains("`labels`"), "{err}");

    let nested = r#"{"name":"P","settings":{"proposal_gate":true,"planning_required":false,
        "plan_review":"human","work_review":"human","memory":true,"quorum":2}}"#;
    let err = from_str::<ProjectCreate>(nested).unwrap_err();
    assert!(err.ends_with("contract: `settings.quorum`"), "{err}");

    let listed = r#"{"outcome":"failed","summary":"s","document_revision_ids":[],"links":[],
        "extra":[{"a":1}]}"#;
    assert!(
        from_str::<ReportInput>(listed)
            .unwrap_err()
            .ends_with("`extra`")
    );
}

#[test]
fn known_fields_that_serialize_away_are_not_unknown() {
    let report = r#"{"outcome":"failed","summary":"s","failure_reason":null,
        "document_revision_ids":[],"links":[]}"#;
    let body: ReportInput = from_str(report).unwrap();
    assert!(body.failure_reason.is_none() && body.links.is_empty());
}

#[test]
fn trailing_content_and_bad_json_are_refused() {
    assert!(from_str::<ProjectCreate>(r#"{"name":"P"} {}"#).is_err());
    assert!(from_str::<ProjectCreate>("{").is_err());
}

#[test]
fn values_are_held_to_the_same_rule() {
    let body: ProjectCreate = from_value(json!({"name": "P"})).unwrap();
    assert_eq!(body.name, "P");

    let settings = json!({"proposal_gate": true, "planning_required": false,
        "plan_review": "human", "work_review": "human", "memory": true, "quorum": 2});
    let err = from_value::<ProjectCreate>(json!({"name": "P", "settings": settings})).unwrap_err();
    assert!(err.ends_with("contract: `settings.quorum`"), "{err}");
    assert!(from_value::<ProjectCreate>(json!({"name": 7})).is_err());
}

#[test]
fn paths_index_lists_and_skip_wrapper_hops() {
    use serde_ignored::Path;
    let items = Path::Map {
        parent: &Path::Root,
        key: "items".into(),
    };
    let item = Path::Seq {
        parent: &items,
        index: 2,
    };
    let wrapped = Path::NewtypeStruct { parent: &item };
    let leaf = Path::Map {
        parent: &wrapped,
        key: "x".into(),
    };
    assert_eq!(dotted(&leaf), "items[2].x");
}
