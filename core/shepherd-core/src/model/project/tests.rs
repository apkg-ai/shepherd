use super::*;

#[test]
fn settings_default_to_the_documented_snapshot() {
    let settings = ProjectSettings::default();
    assert!(settings.proposal_gate);
    assert!(!settings.planning_required);
    assert_eq!(settings.plan_review, ReviewPolicy::Human);
    assert_eq!(settings.work_review, ReviewPolicy::Human);
    assert!(settings.memory);
}

#[test]
fn settings_round_trip_through_snake_case_json() {
    let json = serde_json::to_string(&ProjectSettings::default()).unwrap();
    assert_eq!(
        json,
        "{\"proposal_gate\":true,\"planning_required\":false,\
             \"plan_review\":\"human\",\"work_review\":\"human\",\"memory\":true}"
    );
    let parsed: ProjectSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, ProjectSettings::default());
}

#[test]
fn settings_refuse_json_without_memory() {
    let err = serde_json::from_str::<ProjectSettings>(
        "{\"proposal_gate\":true,\"planning_required\":false,\
             \"plan_review\":\"human\",\"work_review\":\"human\"}",
    )
    .unwrap_err();
    assert!(err.to_string().contains("memory"));
}

#[test]
fn settings_reject_unknown_fields() {
    let err = serde_json::from_str::<ProjectSettings>(
        "{\"proposal_gate\":true,\"planning_required\":false,\
             \"plan_review\":\"human\",\"work_review\":\"human\",\"extra\":1}",
    )
    .unwrap_err();
    assert!(err.to_string().contains("extra"));
}

#[test]
fn type_keys_follow_the_contract_pattern() {
    assert_eq!(validate_type_key("code").unwrap(), "code");
    assert_eq!(validate_type_key("a_1").unwrap(), "a_1");
    assert_eq!(validate_type_key(&"a".repeat(40)).unwrap(), "a".repeat(40));
    for bad in ["", "Bad", "1abc", "_abc", "has-dash", "has space"] {
        assert!(matches!(
            validate_type_key(bad),
            Err(DomainError::Validation { field: "key", .. })
        ));
    }
    assert!(validate_type_key(&"a".repeat(41)).is_err());
}

#[test]
fn type_labels_are_trimmed_and_bounded() {
    assert_eq!(validate_type_label(" Code ").unwrap(), "Code");
    assert!(validate_type_label("   ").is_err());
    assert!(validate_type_label(&"x".repeat(101)).is_err());
}

#[test]
fn builtin_registry_covers_the_seven_documented_types() {
    let keys: Vec<&str> = BUILTIN_TASK_TYPES.iter().map(|(key, _, _)| *key).collect();
    assert_eq!(
        keys,
        [
            "code",
            "research",
            "design",
            "documentation",
            "test",
            "other",
            "memory"
        ]
    );
    for (key, label, runs_last) in BUILTIN_TASK_TYPES {
        assert_eq!(validate_type_key(key).unwrap(), key);
        assert_eq!(label.to_lowercase(), key);
        assert_eq!(runs_last, key == "memory");
    }
}

#[test]
fn review_policy_as_str_matches_serde_names() {
    assert_eq!(ReviewPolicy::Human.as_str(), "human");
    assert_eq!(ReviewPolicy::Agent.as_str(), "agent");
    assert_eq!(ReviewPolicy::None.as_str(), "none");
    for policy in [ReviewPolicy::Human, ReviewPolicy::Agent, ReviewPolicy::None] {
        let json = serde_json::to_string(&policy).unwrap();
        assert_eq!(json, format!("\"{}\"", policy.as_str()));
    }
}
