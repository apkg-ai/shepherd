use shepherd_client::types::{EntityStatus, ProjectCreate, ReportInput};

use super::*;

#[test]
fn bodies_parse_into_the_typed_request() {
    let body: ProjectCreate = parse(r#"{"name":"P"}"#).unwrap();
    assert_eq!(body.name, "P");
}

#[test]
fn keys_the_typed_request_would_drop_are_refused_with_their_path() {
    let err = parse::<ProjectCreate>(r#"{"name":"P","nmae":"x","labels":[1]}"#).unwrap_err();
    assert!(err.contains("`nmae`") && err.contains("`labels`"), "{err}");

    let nested = r#"{"name":"P","settings":{"proposal_gate":true,"planning_required":false,
        "plan_review":"human","work_review":"human","quorum":2}}"#;
    let err = parse::<ProjectCreate>(nested).unwrap_err();
    assert!(err.ends_with("contract: `settings.quorum`"), "{err}");

    let listed = r#"{"outcome":"failed","summary":"s","document_revision_ids":[],"links":[],
        "extra":[{"a":1}]}"#;
    assert!(
        parse::<ReportInput>(listed)
            .unwrap_err()
            .ends_with("`extra`")
    );
}

#[test]
fn known_fields_that_serialize_away_are_not_unknown() {
    let report = r#"{"outcome":"failed","summary":"s","failure_reason":null,
        "document_revision_ids":[],"links":[]}"#;
    let body: ReportInput = parse(report).unwrap();
    assert!(body.failure_reason.is_none() && body.links.is_empty());
}

#[test]
fn trailing_content_and_bad_json_are_refused() {
    assert!(parse::<ProjectCreate>(r#"{"name":"P"} {}"#).is_err());
    assert!(parse::<ProjectCreate>("{").is_err());
}

#[test]
fn contract_enums_parse_from_their_wire_spelling() {
    assert_eq!(wire::<EntityStatus>("open").unwrap(), EntityStatus::Open);
    let err = wire::<EntityStatus>("bogus").unwrap_err();
    assert!(err.contains("bogus"), "{err}");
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
