use std::sync::LazyLock;

use jsonschema::error::ValidationErrorKind;
use jsonschema::{Draft, PatternOptions, ValidationError, ValidatorMap};
use serde_json::{Map, Value, json};
use shepherd_core::error::DomainError;

/// One validator per ExportDocument member, from the served contract; array
/// members validate one element at a time.
pub(super) struct RecordSchemas(ValidatorMap);

static SCHEMAS: LazyLock<RecordSchemas> = LazyLock::new(RecordSchemas::compile);

impl RecordSchemas {
    pub(super) fn get() -> &'static Self {
        &SCHEMAS
    }

    fn compile() -> Self {
        let spec: Value =
            serde_json::from_str(crate::OPENAPI_SPEC).expect("the served contract is JSON");
        let members = spec["components"]["schemas"]["ExportDocument"]["properties"]
            .as_object()
            .expect("the contract defines ExportDocument");
        let targets: Map<String, Value> = members
            .iter()
            .map(|(member, schema)| {
                let target = schema.get("items").unwrap_or(schema);
                (member.clone(), target.clone())
            })
            .collect();
        let root = json!({ "$defs": targets, "components": spec["components"] });
        let map = jsonschema::options()
            .with_draft(Draft::Draft202012)
            .should_validate_formats(true)
            .with_pattern_options(PatternOptions::regex())
            .build_map(&root)
            .expect("export record schemas compile");
        Self(map)
    }

    /// The first violation of `member`'s schema, located under `pointer`.
    pub(super) fn check(
        &self,
        member: &str,
        value: &Value,
        pointer: &str,
    ) -> Result<(), DomainError> {
        let validator = self
            .0
            .get(&format!("#/$defs/{member}"))
            .expect("every ExportDocument member has a schema");
        match validator.iter_errors(value).next() {
            None => Ok(()),
            Some(error) => Err(violation(&error, pointer)),
        }
    }
}

// Keyword-only messages: the validator's own text can echo megabytes of input.
fn violation(error: &ValidationError, pointer: &str) -> DomainError {
    let mut pointer = format!("{pointer}{}", error.instance_path());
    let message = match error.kind() {
        ValidationErrorKind::Required { property } => {
            if let Some(property) = property.as_str() {
                pointer.push('/');
                pointer.push_str(&property.replace('~', "~0").replace('/', "~1"));
            }
            "is required".to_string()
        }
        kind => format!("violates the {} constraint", kind.keyword()),
    };
    DomainError::InvalidImport { pointer, message }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTOR: &str = "01994a00-0000-7000-8000-000000000001";

    fn pointer_and_message(member: &str, value: Value) -> (String, String) {
        match RecordSchemas::get().check(member, &value, "/tasks/3") {
            Err(DomainError::InvalidImport { pointer, message }) => (pointer, message),
            other => panic!("expected an invalid import, got {other:?}"),
        }
    }

    #[test]
    fn every_export_member_has_a_compiled_schema() {
        let spec: Value = serde_json::from_str(crate::OPENAPI_SPEC).unwrap();
        let members = spec["components"]["schemas"]["ExportDocument"]["properties"]
            .as_object()
            .unwrap();
        for member in members.keys() {
            assert!(
                RecordSchemas::get()
                    .0
                    .get(&format!("#/$defs/{member}"))
                    .is_some(),
                "{member}"
            );
        }
    }

    #[test]
    fn violations_point_into_the_record() {
        assert_eq!(
            pointer_and_message(
                "actors",
                json!({ "id": ACTOR, "kind": "human", "revoked": true })
            ),
            ("/tasks/3/label".to_string(), "is required".to_string())
        );
        assert_eq!(
            pointer_and_message(
                "actors",
                json!({ "id": "zzzzzzzz-zzzz-zzzz-zzzz-zzzzzzzzzzzz", "kind": "human", "label": "a", "revoked": true })
            ),
            (
                "/tasks/3/id".to_string(),
                "violates the format constraint".to_string()
            )
        );
    }

    #[test]
    fn long_values_are_never_echoed() {
        let long = "x".repeat(10_000);
        let actor = json!({ "id": ACTOR, "kind": "human", "label": long, "revoked": false });
        let (pointer, message) = pointer_and_message("actors", actor);
        assert_eq!(pointer, "/tasks/3/label");
        assert!(message.len() < 100, "{message}");
    }
}
