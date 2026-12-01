use serde_json::{Map, Value, json};
use shepherd_client::types::{ClaimInputPhase, ReportInput};
use uuid::Uuid;

use super::Args;
use crate::catalog::Catalog;
use crate::result::Failure;

fn object(value: Value) -> Option<Map<String, Value>> {
    match value {
        Value::Object(map) => Some(map),
        _ => unreachable!(),
    }
}

fn refusal(failure: Failure) -> String {
    match failure {
        Failure::Refused(detail) => detail,
        Failure::Client(err) => panic!("expected a local refusal, got {err}"),
    }
}

#[test]
fn names_outside_the_schema_are_refused_before_anything_is_read() {
    let catalog = Catalog::load();
    let def = catalog.get("shepherd_renew_claim").unwrap();
    let detail = refusal(
        Args::new(
            def,
            object(json!({ "claim_id": Uuid::nil(), "lease_token": "x", "actor_id": "y" })),
        )
        .err()
        .unwrap(),
    );
    assert_eq!(
        detail,
        "not arguments of shepherd_renew_claim: `actor_id`, `lease_token`"
    );
}

#[test]
fn missing_and_null_arguments_are_absent() {
    let catalog = Catalog::load();
    let def = catalog.get("shepherd_list_work").unwrap();
    let args = Args::new(def, object(json!({ "cursor": null }))).unwrap();
    assert_eq!(args.opt::<String>("cursor").unwrap(), None);
    assert_eq!(
        refusal(args.get::<Uuid>("project_id").err().unwrap()),
        "`project_id` is required"
    );
    let args = Args::new(def, None).unwrap();
    assert_eq!(args.opt::<u32>("limit").unwrap(), None);
}

#[test]
fn values_decode_with_their_wire_spelling_and_name_the_argument_on_failure() {
    let catalog = Catalog::load();
    let def = catalog.get("shepherd_list_work").unwrap();
    let args = Args::new(def, object(json!({ "phase": "execute", "limit": "ten" }))).unwrap();
    assert_eq!(
        args.get::<ClaimInputPhase>("phase").unwrap(),
        ClaimInputPhase::Execute
    );
    assert!(refusal(args.opt::<u32>("limit").err().unwrap()).starts_with("`limit`: "));
}

#[test]
fn the_body_is_rebuilt_from_its_own_fields_only() {
    let catalog = Catalog::load();
    let def = catalog.get("shepherd_report_claim").unwrap();
    let args = Args::new(
        def,
        object(json!({
            "project_id": Uuid::nil(),
            "claim_id": Uuid::nil(),
            "idempotency_key": Uuid::nil(),
            "outcome": "succeeded",
            "summary": "done",
            "document_revision_ids": [],
            "links": [],
        })),
    )
    .unwrap();
    let body: ReportInput = args.body().unwrap();
    assert_eq!(body.summary, "done");
}

#[test]
fn a_body_that_does_not_decode_is_refused_locally() {
    let catalog = Catalog::load();
    let def = catalog.get("shepherd_report_claim").unwrap();
    let args = Args::new(
        def,
        object(json!({ "outcome": "succeeded", "document_revision_ids": [], "links": [] })),
    )
    .unwrap();
    let detail = refusal(args.body::<ReportInput>().err().unwrap());
    assert!(detail.contains("summary"), "{detail}");
    let args = Args::new(
        def,
        object(json!({ "outcome": "succeeded", "summary": "done", "links": [{ "url": "x" }] })),
    )
    .unwrap();
    let detail = refusal(args.body::<ReportInput>().err().unwrap());
    assert!(detail.contains("expected a string"), "{detail}");
}

#[test]
fn protocol_arguments_become_call_options() {
    let catalog = Catalog::load();
    let def = catalog.get("shepherd_update_task").unwrap();
    let args = Args::new(def, object(json!({ "expected_revision": 0 }))).unwrap();
    assert!(refusal(args.guarded().err().unwrap()).contains("idempotency_key"));
    let args = Args::new(
        def,
        object(json!({ "expected_revision": 3, "idempotency_key": Uuid::nil() })),
    )
    .unwrap();
    assert!(args.guarded().is_ok());
    let args = Args::new(
        def,
        object(json!({ "expected_revision": -1, "idempotency_key": Uuid::nil() })),
    )
    .unwrap();
    assert!(refusal(args.guarded().err().unwrap()).starts_with("`expected_revision`: "));
}
