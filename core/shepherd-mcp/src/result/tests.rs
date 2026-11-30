use rmcp::model::CallToolResult;
use serde_json::{Value, json};
use shepherd_client::Error;
use shepherd_client::types::Problem;
use uuid::Uuid;

use super::{Failure, failure, success};
use crate::catalog::{Effect, Entry, TOOLS};

fn entry(effect: Effect, replays: bool) -> &'static Entry {
    TOOLS
        .iter()
        .find(|entry| entry.effect == effect && entry.replays == replays)
        .unwrap()
}

fn structured(result: &CallToolResult) -> &Value {
    result.structured_content.as_ref().unwrap()
}

fn transport() -> Failure {
    Failure::Client(Error::Transport {
        message: "connection reset".into(),
        attempts: 4,
        source: None,
    })
}

#[test]
fn a_response_is_structured_content_with_its_json_as_text() {
    let result = success(json!({ "id": 1 }));
    assert_eq!(result.is_error, Some(false));
    assert_eq!(structured(&result), &json!({ "id": 1 }));
    assert_eq!(result.content[0].as_text().unwrap().text, r#"{"id":1}"#);
}

#[test]
fn a_problem_reaches_the_model_unchanged() {
    let problem = Problem {
        code: "revision_conflict".into(),
        detail: "stale".into(),
        errors: None,
        request_id: Uuid::from_u128(7),
        status: 412,
        title: "Precondition Failed".into(),
        r#type: "about:blank".into(),
    };
    let expected = serde_json::to_value(&problem).unwrap();
    let result = failure(
        Failure::Client(Error::Api(Box::new(problem))),
        entry(Effect::Write, true),
    );
    assert_eq!(result.is_error, Some(true));
    assert_eq!(structured(&result), &expected);
}

#[test]
fn a_local_refusal_is_usage_with_a_known_outcome() {
    let result = failure(
        Failure::Refused("`x` is required".into()),
        entry(Effect::Read, true),
    );
    assert_eq!(result.is_error, Some(true));
    assert_eq!(
        structured(&result),
        &json!({ "code": "client_usage", "detail": "`x` is required", "unknown_outcome": false })
    );
}

#[test]
fn a_lost_reply_is_an_unknown_outcome_with_the_retry_rule_for_the_tool() {
    for (effect, replays, rule) in [
        (Effect::Read, true, "safe to repeat"),
        (Effect::Write, true, "same idempotency_key"),
        (Effect::Write, false, "(#99)"),
        (Effect::Destructive, false, "(#99)"),
    ] {
        let result = failure(transport(), entry(effect, replays));
        let body = structured(&result);
        assert_eq!(result.is_error, Some(true));
        assert_eq!(body["code"], "client_transport");
        assert_eq!(body["unknown_outcome"], true);
        let detail = body["detail"].as_str().unwrap();
        assert!(detail.contains(rule), "{effect:?}/{replays}: {detail}");
    }
}

#[test]
fn an_unreadable_success_is_known_but_must_be_reread() {
    let decode = |status| {
        Failure::Client(Error::Decode {
            status,
            message: "missing field".into(),
        })
    };
    let result = failure(decode(201), entry(Effect::Write, true));
    let body = structured(&result);
    assert_eq!(result.is_error, Some(true));
    assert_eq!(body["unknown_outcome"], false);
    assert!(
        body["detail"]
            .as_str()
            .unwrap()
            .contains("read the resource again")
    );

    let result = failure(decode(502), entry(Effect::Write, true));
    let body = structured(&result);
    assert_eq!(body["unknown_outcome"], false);
    assert!(
        !body["detail"]
            .as_str()
            .unwrap()
            .contains("read the resource again")
    );
}
