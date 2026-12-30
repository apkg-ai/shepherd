use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    Counts, LifecycleRecord, Revision, typed_id_serde, typed_uuid, validate_required_text,
};
use crate::error::DomainError;

typed_uuid!(ProjectId);
typed_uuid!(TaskTypeId);
typed_id_serde!(serde_task_type_id, TaskTypeId);

pub(crate) const NAME_MAX_CHARS: usize = 200;
pub(crate) const DESCRIPTION_MAX_CHARS: usize = 10_000;
pub(crate) const LABEL_MAX_CHARS: usize = 100;
pub(crate) const REASON_MAX_CHARS: usize = 2_000;
const KEY_MAX_LEN: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewPolicy {
    Human,
    Agent,
    None,
}

impl ReviewPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            ReviewPolicy::Human => "human",
            ReviewPolicy::Agent => "agent",
            ReviewPolicy::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSettings {
    pub proposal_gate: bool,
    pub planning_required: bool,
    pub plan_review: ReviewPolicy,
    pub work_review: ReviewPolicy,
    pub memory: bool,
}

impl Default for ProjectSettings {
    // Defaults fixed by the product scope (plan/00).
    fn default() -> Self {
        Self {
            proposal_gate: true,
            planning_required: false,
            plan_review: ReviewPolicy::Human,
            work_review: ReviewPolicy::Human,
            memory: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(with = "super::content::serde_project_id")]
    pub id: ProjectId,
    #[serde(with = "super::content::serde_revision")]
    pub revision: Revision,
    #[serde(with = "super::claim::serde_datetime")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "super::claim::serde_datetime")]
    pub updated_at: DateTime<Utc>,
    pub name: String,
    pub description: String,
    pub settings: ProjectSettings,
    pub archived: bool,
    pub epic_counts: Counts,
    pub archive: Option<LifecycleRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskType {
    #[serde(with = "serde_task_type_id")]
    pub id: TaskTypeId,
    #[serde(with = "super::content::serde_revision")]
    pub revision: Revision,
    #[serde(with = "super::claim::serde_datetime")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "super::claim::serde_datetime")]
    pub updated_at: DateTime<Utc>,
    #[serde(with = "super::content::serde_project_id")]
    pub project_id: ProjectId,
    pub key: String,
    pub label: String,
    pub archived: bool,
    pub builtin: bool,
    pub requires_pull_request: bool,
    pub runs_last: bool,
}

pub const BUILTIN_TASK_TYPES: [(&str, &str, bool); 7] = [
    ("code", "Code", false),
    ("research", "Research", false),
    ("design", "Design", false),
    ("documentation", "Documentation", false),
    ("test", "Test", false),
    ("other", "Other", false),
    ("memory", "Memory", true),
];

#[derive(Debug, Clone, Default)]
pub struct ProjectCreate {
    pub name: String,
    pub description: Option<String>,
    pub settings: Option<ProjectSettings>,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Full snapshot replacement; the contract has no per-field settings patch.
    pub settings: Option<ProjectSettings>,
}

#[derive(Debug, Clone)]
pub struct TaskTypeCreate {
    pub key: String,
    pub label: String,
    pub requires_pull_request: Option<bool>,
    pub runs_last: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct TaskTypePatch {
    pub label: Option<String>,
    // Contract TaskTypePatch field; archive is one-way, so only Some(true) is valid.
    pub archived: Option<bool>,
    pub requires_pull_request: Option<bool>,
    pub runs_last: Option<bool>,
}

// Contract pattern ^[a-z][a-z0-9_]{0,39}$; keys are immutable once created.
pub(crate) fn validate_type_key(value: &str) -> Result<String, DomainError> {
    let bytes = value.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= KEY_MAX_LEN
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_');
    if valid {
        Ok(value.to_string())
    } else {
        Err(DomainError::Validation {
            field: "key",
            message: "must match ^[a-z][a-z0-9_]{0,39}$".into(),
        })
    }
}

pub(crate) fn validate_type_label(value: &str) -> Result<String, DomainError> {
    validate_required_text("label", value, LABEL_MAX_CHARS)
}

#[cfg(test)]
mod tests;
