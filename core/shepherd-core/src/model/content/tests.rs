use super::*;

fn create_input() -> DocumentCreate {
    DocumentCreate {
        owner: DocumentOwner::Task(TaskId::from_uuid(Uuid::nil())),
        kind: DocumentKind::Plan,
        title: "Plan".into(),
        body: "# body".into(),
        links: Vec::new(),
    }
}

#[test]
fn document_owner_kind_round_trips_stored_strings() {
    for kind in [
        DocumentOwnerKind::Project,
        DocumentOwnerKind::Epic,
        DocumentOwnerKind::Task,
    ] {
        assert_eq!(DocumentOwnerKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(DocumentOwnerKind::parse("goal"), None);
}

#[test]
fn document_kind_round_trips_stored_strings() {
    for kind in [
        DocumentKind::Brief,
        DocumentKind::Plan,
        DocumentKind::Finding,
        DocumentKind::Handoff,
        DocumentKind::Note,
        DocumentKind::Decision,
    ] {
        assert_eq!(DocumentKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(DocumentKind::parse("report"), None);
}

#[test]
fn only_notes_are_allowed_on_terminal_owners() {
    assert!(DocumentKind::Note.allowed_on_terminal_owner());
    for kind in [
        DocumentKind::Brief,
        DocumentKind::Plan,
        DocumentKind::Finding,
        DocumentKind::Handoff,
        DocumentKind::Decision,
    ] {
        assert!(!kind.allowed_on_terminal_owner(), "{kind:?}");
    }
}

#[test]
fn document_kind_serde_uses_wire_vocabulary() {
    let json = serde_json::to_string(&DocumentKind::Handoff).unwrap();
    assert_eq!(json, r#""handoff""#);
    let parsed: DocumentOwnerKind = serde_json::from_str(r#""epic""#).unwrap();
    assert_eq!(parsed, DocumentOwnerKind::Epic);
}

#[test]
fn document_owner_reports_kind_and_id() {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    let project = ProjectId::generate(now);
    let epic = EpicId::generate(now);
    let task = TaskId::generate(now);
    let cases = [
        (
            DocumentOwner::Project(project),
            DocumentOwnerKind::Project,
            project.as_uuid(),
        ),
        (
            DocumentOwner::Epic(epic),
            DocumentOwnerKind::Epic,
            epic.as_uuid(),
        ),
        (
            DocumentOwner::Task(task),
            DocumentOwnerKind::Task,
            task.as_uuid(),
        ),
    ];
    for (owner, kind, id) in cases {
        assert_eq!(owner.kind(), kind);
        assert_eq!(owner.id(), id);
        assert_eq!(DocumentOwner::from_parts(kind, id), owner);
    }
}

#[test]
fn document_round_trips_through_json() {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    let document = Document {
        id: DocumentId::from_uuid(Uuid::nil()),
        revision: Revision::INITIAL,
        created_at: now,
        updated_at: now,
        project_id: ProjectId::from_uuid(Uuid::nil()),
        owner_kind: DocumentOwnerKind::Task,
        owner_id: Uuid::nil(),
        kind: DocumentKind::Plan,
        title: "Plan".into(),
        latest_revision_id: DocumentRevisionId::from_uuid(Uuid::nil()),
    };
    let json = serde_json::to_string(&document).unwrap();
    let parsed: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, document);
}

#[test]
fn document_revision_round_trips_through_json() {
    let now: DateTime<Utc> = "2026-09-14T00:00:00Z".parse().unwrap();
    let revision = DocumentRevision {
        id: DocumentRevisionId::from_uuid(Uuid::nil()),
        document_id: DocumentId::from_uuid(Uuid::nil()),
        number: 2,
        body: "# body".into(),
        links: vec!["https://example.com/artifact".into()],
        actor_id: ActorId::from_uuid(Uuid::nil()),
        created_at: now,
    };
    let json = serde_json::to_string(&revision).unwrap();
    let parsed: DocumentRevision = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, revision);
}

#[test]
fn stored_revision_below_one_fails_deserialization() {
    let err = serde_json::from_str::<Document>(
        r#"{"id":"00000000-0000-0000-0000-000000000000","revision":0,
               "created_at":"2026-09-14T00:00:00.000Z","updated_at":"2026-09-14T00:00:00.000Z",
               "project_id":"00000000-0000-0000-0000-000000000000","owner_kind":"task",
               "owner_id":"00000000-0000-0000-0000-000000000000","kind":"plan","title":"t",
               "latest_revision_id":"00000000-0000-0000-0000-000000000000"}"#,
    )
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("revision must be between 1 and 2147483647")
    );
}

#[test]
fn revision_number_outside_the_contract_range_fails_deserialization() {
    let json = |number: &str| {
        format!(
            r#"{{"id":"00000000-0000-0000-0000-000000000000",
                    "document_id":"00000000-0000-0000-0000-000000000000",
                    "number":{number},"body":"","links":[],
                    "actor_id":"00000000-0000-0000-0000-000000000000",
                    "created_at":"2026-09-14T00:00:00.000Z"}}"#
        )
    };
    assert!(serde_json::from_str::<DocumentRevision>(&json("1")).is_ok());
    for number in ["0", "-1", "2147483648"] {
        let err = serde_json::from_str::<DocumentRevision>(&json(number)).unwrap_err();
        assert!(
            err.to_string()
                .contains("number must be between 1 and 2147483647"),
            "{number}"
        );
    }
}

#[test]
fn validate_document_create_trims_title() {
    let input = DocumentCreate {
        title: "  Plan  ".into(),
        ..create_input()
    };
    assert_eq!(validate_document_create(&input).unwrap(), "Plan");
}

#[test]
fn validate_document_create_enforces_title_limits() {
    for title in [
        String::new(),
        "   ".into(),
        "x".repeat(DOC_TITLE_MAX_CHARS + 1),
    ] {
        let input = DocumentCreate {
            title,
            ..create_input()
        };
        let err = validate_document_create(&input).unwrap_err();
        assert!(matches!(
            err,
            DomainError::Validation { field: "title", .. }
        ));
    }
    let at_limit = DocumentCreate {
        title: "x".repeat(DOC_TITLE_MAX_CHARS),
        ..create_input()
    };
    assert!(validate_document_create(&at_limit).is_ok());
}

#[test]
fn validate_document_create_enforces_body_limit() {
    let at_limit = DocumentCreate {
        body: "x".repeat(DOC_BODY_MAX_CHARS),
        ..create_input()
    };
    assert!(validate_document_create(&at_limit).is_ok());
    let oversize = DocumentCreate {
        body: "x".repeat(DOC_BODY_MAX_CHARS + 1),
        ..create_input()
    };
    let err = validate_document_create(&oversize).unwrap_err();
    assert!(matches!(err, DomainError::Validation { field: "body", .. }));
}

#[test]
fn validate_revision_create_enforces_body_and_links() {
    assert!(
        validate_revision_create(&RevisionCreate {
            body: String::new(),
            links: vec!["https://example.com".into()],
        })
        .is_ok(),
        "empty body is legitimate content"
    );
    let err = validate_revision_create(&RevisionCreate {
        body: "x".repeat(DOC_BODY_MAX_CHARS + 1),
        links: Vec::new(),
    })
    .unwrap_err();
    assert!(matches!(err, DomainError::Validation { field: "body", .. }));
    let err = validate_revision_create(&RevisionCreate {
        body: String::new(),
        links: vec!["ftp://example.com".into()],
    })
    .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "links", .. }
    ));
}

#[test]
fn validate_links_enforces_count_and_entry_length() {
    let too_many: Vec<String> = (0..MAX_LINKS + 1)
        .map(|_| "https://example.com".to_string())
        .collect();
    let err = validate_links("links", &too_many).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "links", .. }
    ));

    let at_count: Vec<String> = (0..MAX_LINKS)
        .map(|_| "https://example.com".to_string())
        .collect();
    assert!(validate_links("links", &at_count).is_ok());

    let at_length = format!(
        "https://example.com/{}",
        "x".repeat(LINK_MAX_CHARS - "https://example.com/".len())
    );
    assert_eq!(at_length.chars().count(), LINK_MAX_CHARS);
    assert!(validate_link_entry("links", &at_length).is_ok());

    let over_length = format!("{at_length}x");
    let err = validate_link_entry("links", &over_length).unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "links", .. }
    ));
}

#[test]
fn link_safety_accepts_http_and_https_only() {
    for link in [
        "http://example.com",
        "https://example.com",
        "HTTPS://EXAMPLE.COM",
        "https://example.com/path?query=1#fragment",
        "https://example.com:8443/artifact",
    ] {
        assert!(
            validate_link_entry("links", link).is_ok(),
            "{link} must be accepted"
        );
    }
}

#[test]
fn link_safety_rejects_unsafe_schemes_and_credentials() {
    for link in [
        "javascript:alert(1)",
        "javascript://example.com",
        "data:text/html;base64,AAAA",
        "file:///etc/passwd",
        "ftp://example.com",
        "http:/example.com",
        "//example.com",
        "example.com/artifact",
        "http://",
        "http://user:secret@example.com",
        "http://user@example.com",
        "https://example.com/with space",
        "https://example.com/with\nnewline",
        "https://exam\u{00AD}ple.com/x",
        "https://example.com/\u{200B}x",
        "https://example.com/\u{202E}x",
        "https://example.com/\u{2067}x",
        "https://example.com/\u{061C}x",
        "https://example.com/\u{180E}x",
        "https://example.com/\u{E0041}x",
        "https://ex\u{E4}mple.com/x",
        "\u{FEFF}https://example.com",
        "",
    ] {
        let err = validate_link_entry("links", link).unwrap_err();
        assert!(
            matches!(err, DomainError::Validation { field: "links", .. }),
            "{link:?} must be rejected"
        );
    }
}

#[test]
fn link_safety_credentials_after_authority_are_allowed() {
    // '@' in the path or query is not userinfo.
    for link in [
        "https://example.com/users/@alice",
        "https://example.com/search?q=a@b",
    ] {
        assert!(
            validate_link_entry("links", link).is_ok(),
            "{link} must be accepted"
        );
    }
}
