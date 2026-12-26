use super::*;

#[test]
fn session_outcome_round_trips_stored_strings() {
    for outcome in [SessionOutcome::Succeeded, SessionOutcome::Failed] {
        assert_eq!(SessionOutcome::parse(outcome.as_str()), Some(outcome));
    }
    assert_eq!(SessionOutcome::parse("partial"), None);
}

#[test]
fn session_outcome_serde_uses_wire_vocabulary() {
    let json = serde_json::to_string(&SessionOutcome::Succeeded).unwrap();
    assert_eq!(json, r#""succeeded""#);
    let parsed: SessionOutcome = serde_json::from_str(r#""failed""#).unwrap();
    assert_eq!(parsed, SessionOutcome::Failed);
}

#[test]
fn session_round_trips_through_json() {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    let session = Session {
        id: Uuid::nil(),
        task_id: TaskId::from_uuid(Uuid::nil()),
        claim_id: Uuid::nil(),
        actor_id: ActorId::from_uuid(Uuid::nil()),
        phase: ClaimPhase::Execute,
        started_at: now,
        ended_at: now,
        outcome: SessionOutcome::Succeeded,
        summary: "done".into(),
        failure_reason: String::new(),
        pull_request_url: String::new(),
        document_revision_ids: vec![Uuid::nil()],
        links: serde_json::json!([]),
    };
    let json = serde_json::to_string(&session).unwrap();
    let parsed: Session = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, session);
}

#[test]
fn validate_rejects_blank_failure_reason_on_failed_report() {
    let input = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "s".into(),
        failure_reason: String::new(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&input).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "failure_reason",
            ..
        }
    ));
}

#[test]
fn validate_rejects_nonempty_failure_reason_on_succeeded_report() {
    let input = ReportInput {
        outcome: SessionOutcome::Succeeded,
        summary: "s".into(),
        failure_reason: "oops".into(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&input).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "failure_reason",
            ..
        }
    ));
}

#[test]
fn validate_rejects_non_array_links() {
    let input = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "s".into(),
        failure_reason: "boom".into(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!({}),
    };
    let err = validate_report_input(&input).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "links", .. }
    ));
}

#[test]
fn validate_rejects_blank_summary() {
    let input = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: String::new(),
        failure_reason: "boom".into(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&input).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "summary",
            ..
        }
    ));
}

#[test]
fn validate_rejects_whitespace_only_summary() {
    let input = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "   ".into(),
        failure_reason: "boom".into(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&input).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "summary",
            ..
        }
    ));
}

#[test]
fn validate_rejects_oversize_summary_and_failure_reason() {
    let oversize_summary = ReportInput {
        outcome: SessionOutcome::Succeeded,
        summary: "x".repeat(SUMMARY_MAX_CHARS + 1),
        failure_reason: String::new(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&oversize_summary).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "summary",
            ..
        }
    ));
    let oversize_reason = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "s".into(),
        failure_reason: "x".repeat(FAILURE_REASON_MAX_CHARS + 1),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&oversize_reason).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "failure_reason",
            ..
        }
    ));
}

#[test]
fn validate_rejects_more_than_50_revisions() {
    let input = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "s".into(),
        failure_reason: "boom".into(),
        pull_request_url: None,
        document_revision_ids: vec![Uuid::nil(); MAX_DOCUMENT_REVISION_IDS + 1],
        links: serde_json::json!([]),
    };
    let err = validate_report_input(&input).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "document_revision_ids",
            ..
        }
    ));
}

#[test]
fn validate_rejects_oversized_non_string_and_unsafe_links() {
    let oversize = format!(
        "https://example.com/{}",
        "x".repeat(crate::model::content::LINK_MAX_CHARS)
    );
    for links in [
        serde_json::json!(["https://example.com", 7]),
        serde_json::json!([{"uri": "x"}]),
        serde_json::json!([oversize]),
        serde_json::json!(["javascript:alert(1)"]),
        serde_json::json!(["http://user:secret@example.com"]),
        serde_json::json!(
            (0..MAX_LINKS + 1)
                .map(|_| "https://example.com")
                .collect::<Vec<_>>()
        ),
    ] {
        let input = ReportInput {
            outcome: SessionOutcome::Failed,
            summary: "s".into(),
            failure_reason: "boom".into(),
            pull_request_url: None,
            document_revision_ids: Vec::new(),
            links: links.clone(),
        };
        let err = validate_report_input(&input).unwrap_err();
        assert!(
            matches!(err, DomainError::Validation { field: "links", .. }),
            "links {links} must be rejected"
        );
    }
}

#[test]
fn validate_accepts_safe_links() {
    let input = ReportInput {
        outcome: SessionOutcome::Failed,
        summary: "s".into(),
        failure_reason: "boom".into(),
        pull_request_url: None,
        document_revision_ids: Vec::new(),
        links: serde_json::json!(["https://example.com/artifact", "http://example.com"]),
    };
    assert!(validate_report_input(&input).is_ok());
}
