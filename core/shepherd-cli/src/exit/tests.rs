use serde_json::json;

use super::*;

fn api(status: u16) -> Failure {
    let problem = json!({
        "code": "c",
        "detail": "d",
        "request_id": "01994a00-0000-7000-8000-000000000001",
        "status": status,
        "title": "t",
        "type": "urn:shepherd:error:c",
    });
    Failure::Client(Error::Api(Box::new(
        serde_json::from_value(problem).unwrap(),
    )))
}

fn reported(failure: &Failure, json: bool) -> String {
    let mut out = Vec::new();
    failure.report(json, &mut out);
    String::from_utf8(out).unwrap()
}

#[test]
fn problem_statuses_map_to_the_plan_09_classes() {
    let table = [
        (400, 2),
        (413, 2),
        (415, 2),
        (422, 2),
        (428, 2),
        (401, 3),
        (403, 3),
        (404, 4),
        (409, 5),
        (412, 5),
        (500, 7),
        (503, 7),
    ];
    for (status, code) in table {
        assert_eq!(api(status).exit_code(), code, "status {status}");
    }
}

#[test]
fn local_failures_map_to_usage_conflict_and_unknown_outcome() {
    let usage = Failure::Client(Error::Usage {
        message: "m".into(),
    });
    let transport = Failure::Client(Error::Transport {
        message: "m".into(),
        attempts: 3,
        source: None,
    });
    let decode = Failure::Client(Error::Decode {
        status: 200,
        message: "m".into(),
    });
    let resync = Failure::Resync {
        cursor: Some("7".into()),
        reason: "cursor_expired".into(),
    };
    assert_eq!(Failure::Usage("m".into()).exit_code(), 2);
    assert_eq!(usage.exit_code(), 2);
    assert_eq!(resync.exit_code(), 5);
    assert_eq!(transport.exit_code(), 6);
    assert_eq!(decode.exit_code(), 6);
    assert_eq!(Failure::Unsaved("m".into()).exit_code(), 6);
}

fn unreadable(status: u16) -> Failure {
    Failure::Client(Error::Decode {
        status,
        message: "expected problem+json error body".into(),
    })
}

#[test]
fn unreadable_error_replies_keep_their_status_class() {
    for (status, code) in [(401, 3), (404, 4), (409, 5), (422, 2), (500, 7), (503, 7)] {
        let failure = unreadable(status);
        assert_eq!(failure.exit_code(), code, "status {status}");
        let message = reported(&failure, false);
        assert!(!message.contains("accepted"), "{message}");
    }
    assert!(reported(&unreadable(200), false).contains("accepted the command"));
}

#[test]
fn unsaved_replies_report_that_the_command_ran() {
    let unsaved = Failure::Unsaved("claim c was granted".into());
    let report: Value = serde_json::from_str(&reported(&unsaved, true)).unwrap();
    assert_eq!(
        report,
        json!({ "code": "client_output", "detail": "claim c was granted", "unknown_outcome": false })
    );
    assert_eq!(reported(&unsaved, false), "error: claim c was granted\n");
}

#[test]
fn human_reports_escape_control_characters_but_keep_line_breaks() {
    let usage = Failure::Usage("body \u{1b}[31m: bad\nnext".into());
    assert_eq!(
        reported(&usage, false),
        "error: body \\u{1b}[31m: bad\nnext\n"
    );
}

#[test]
fn json_reports_carry_the_problem_or_a_local_code_without_a_request_id() {
    let problem: Value = serde_json::from_str(&reported(&api(404), true)).unwrap();
    assert_eq!(problem["status"], 404);
    assert_eq!(
        problem["request_id"],
        "01994a00-0000-7000-8000-000000000001"
    );

    let usage: Value =
        serde_json::from_str(&reported(&Failure::Usage("bad".into()), true)).unwrap();
    assert_eq!(
        usage,
        json!({ "code": "client_usage", "detail": "bad", "unknown_outcome": false })
    );

    let resync = Failure::Resync {
        cursor: None,
        reason: "cursor_ahead".into(),
    };
    let resync: Value = serde_json::from_str(&reported(&resync, true)).unwrap();
    assert_eq!(
        resync,
        json!({ "code": "resync_required", "cursor": null, "reason": "cursor_ahead" })
    );
}

#[test]
fn human_reports_name_the_next_step() {
    let resync = Failure::Resync {
        cursor: Some("42".into()),
        reason: "cursor_expired".into(),
    };
    assert_eq!(
        reported(&resync, false),
        "error: resync required (cursor_expired): refetch the project, then reconnect with --after 42\n"
    );
    let problem = reported(&api(409), false);
    assert_eq!(
        problem,
        "error: 409 c: d (request 01994a00-0000-7000-8000-000000000001)\n"
    );
}
