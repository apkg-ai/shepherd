use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::claim::{serde_actor_id, serde_datetime, serde_uuid};
use super::{ActorId, EpicId, ProjectId, Revision, TaskId, typed_id_serde, typed_uuid};
use crate::error::DomainError;

pub(crate) const DOC_TITLE_MAX_CHARS: usize = 200;
pub(crate) const DOC_BODY_MAX_CHARS: usize = 65_536;
// Wire limits shared with ReportInput links (plan/contracts).
pub(crate) const MAX_LINKS: usize = 50;
pub(crate) const LINK_MAX_CHARS: usize = 2_048;

typed_uuid!(DocumentId);
typed_uuid!(DocumentRevisionId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentOwnerKind {
    #[serde(rename = "project")]
    Project,
    #[serde(rename = "epic")]
    Epic,
    #[serde(rename = "task")]
    Task,
}

impl DocumentOwnerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DocumentOwnerKind::Project => "project",
            DocumentOwnerKind::Epic => "epic",
            DocumentOwnerKind::Task => "task",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "project" => Some(DocumentOwnerKind::Project),
            "epic" => Some(DocumentOwnerKind::Epic),
            "task" => Some(DocumentOwnerKind::Task),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentKind {
    #[serde(rename = "brief")]
    Brief,
    #[serde(rename = "plan")]
    Plan,
    #[serde(rename = "finding")]
    Finding,
    #[serde(rename = "handoff")]
    Handoff,
    #[serde(rename = "note")]
    Note,
    #[serde(rename = "decision")]
    Decision,
    #[serde(rename = "memory")]
    Memory,
}

impl DocumentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DocumentKind::Brief => "brief",
            DocumentKind::Plan => "plan",
            DocumentKind::Finding => "finding",
            DocumentKind::Handoff => "handoff",
            DocumentKind::Note => "note",
            DocumentKind::Decision => "decision",
            DocumentKind::Memory => "memory",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "brief" => Some(DocumentKind::Brief),
            "plan" => Some(DocumentKind::Plan),
            "finding" => Some(DocumentKind::Finding),
            "handoff" => Some(DocumentKind::Handoff),
            "note" => Some(DocumentKind::Note),
            "decision" => Some(DocumentKind::Decision),
            "memory" => Some(DocumentKind::Memory),
            _ => None,
        }
    }

    // Terminal unarchived entities accept only contextual notes (plan/03
    // "plans ... cannot be replaced").
    pub(crate) fn allowed_on_terminal_owner(self) -> bool {
        matches!(self, DocumentKind::Note)
    }

    // plan/04: successful execution cites at least one finding/handoff output.
    pub(crate) fn is_execute_output(self) -> bool {
        matches!(self, DocumentKind::Finding | DocumentKind::Handoff)
    }
}

typed_id_serde!(serde_document_id, DocumentId);
typed_id_serde!(serde_document_revision_id, DocumentRevisionId);
typed_id_serde!(pub(super) serde_project_id, ProjectId);

pub(super) mod serde_revision {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::model::Revision;

    pub fn serialize<S: Serializer>(revision: &Revision, s: S) -> Result<S::Ok, S::Error> {
        revision.value().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Revision, D::Error> {
        let value = i64::deserialize(d)?;
        Revision::from_stored("revision", value)
            .map_err(|_| serde::de::Error::custom("revision must be between 1 and 2147483647"))
    }
}

// plan/contracts DocumentRevision: number minimum 1, int32 maximum. One guard
// shared by serde and the storage row mapper.
pub(crate) fn revision_number_from_stored(value: i64) -> Option<i64> {
    (1..=i32::MAX as i64).contains(&value).then_some(value)
}

fn deserialize_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let value = i64::deserialize(d)?;
    revision_number_from_stored(value)
        .ok_or_else(|| serde::de::Error::custom("number must be between 1 and 2147483647"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    #[serde(with = "serde_document_id")]
    pub id: DocumentId,
    #[serde(with = "serde_revision")]
    pub revision: Revision,
    #[serde(with = "serde_datetime")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "serde_datetime")]
    pub updated_at: DateTime<Utc>,
    #[serde(with = "serde_project_id")]
    pub project_id: ProjectId,
    pub owner_kind: DocumentOwnerKind,
    #[serde(with = "serde_uuid")]
    pub owner_id: Uuid,
    pub kind: DocumentKind,
    pub title: String,
    #[serde(with = "serde_document_revision_id")]
    pub latest_revision_id: DocumentRevisionId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentRevision {
    #[serde(with = "serde_document_revision_id")]
    pub id: DocumentRevisionId,
    #[serde(with = "serde_document_id")]
    pub document_id: DocumentId,
    #[serde(deserialize_with = "deserialize_number")]
    pub number: i64,
    pub body: String,
    pub links: Vec<String>,
    #[serde(with = "serde_actor_id")]
    pub actor_id: ActorId,
    #[serde(with = "serde_datetime")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentOwner {
    Project(ProjectId),
    Epic(EpicId),
    Task(TaskId),
}

impl DocumentOwner {
    pub fn from_parts(kind: DocumentOwnerKind, id: Uuid) -> Self {
        match kind {
            DocumentOwnerKind::Project => DocumentOwner::Project(ProjectId::from_uuid(id)),
            DocumentOwnerKind::Epic => DocumentOwner::Epic(EpicId::from_uuid(id)),
            DocumentOwnerKind::Task => DocumentOwner::Task(TaskId::from_uuid(id)),
        }
    }

    pub fn kind(&self) -> DocumentOwnerKind {
        match self {
            DocumentOwner::Project(_) => DocumentOwnerKind::Project,
            DocumentOwner::Epic(_) => DocumentOwnerKind::Epic,
            DocumentOwner::Task(_) => DocumentOwnerKind::Task,
        }
    }

    pub fn id(&self) -> Uuid {
        match self {
            DocumentOwner::Project(id) => id.as_uuid(),
            DocumentOwner::Epic(id) => id.as_uuid(),
            DocumentOwner::Task(id) => id.as_uuid(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DocumentCreate {
    pub owner: DocumentOwner,
    pub kind: DocumentKind,
    pub title: String,
    pub body: String,
    pub links: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RevisionCreate {
    pub body: String,
    pub links: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct SelectPlanInput {
    pub document_revision_id: Uuid,
}

/// Returns the trimmed title.
pub(crate) fn validate_document_create(input: &DocumentCreate) -> Result<String, DomainError> {
    let title = super::validate_required_text("title", &input.title, DOC_TITLE_MAX_CHARS)?;
    super::validate_long_text("body", &input.body, DOC_BODY_MAX_CHARS)?;
    validate_links("links", &input.links)?;
    Ok(title)
}

pub(crate) fn validate_revision_create(input: &RevisionCreate) -> Result<(), DomainError> {
    super::validate_long_text("body", &input.body, DOC_BODY_MAX_CHARS)?;
    validate_links("links", &input.links)
}

pub(crate) fn validate_links(field: &'static str, links: &[String]) -> Result<(), DomainError> {
    if links.len() > MAX_LINKS {
        return Err(DomainError::Validation {
            field,
            message: format!("must contain at most {MAX_LINKS} entries"),
        });
    }
    for link in links {
        validate_link_entry(field, link)?;
    }
    Ok(())
}

pub(crate) fn validate_link_entry(field: &'static str, value: &str) -> Result<(), DomainError> {
    if value.chars().count() > LINK_MAX_CHARS {
        return Err(DomainError::Validation {
            field,
            message: format!("each entry must be at most {LINK_MAX_CHARS} characters"),
        });
    }
    if !link_is_safe(value) {
        return Err(DomainError::Validation {
            field,
            message: "each entry must be an http(s) URL without embedded credentials".into(),
        });
    }
    Ok(())
}

// plan/07: HTTP(S) artifact links only; reject credentials in URLs and
// javascript/data/file schemes. Hand-rolled: no url crate is pinned for core.
fn link_is_safe(value: &str) -> bool {
    // RFC 3986 URLs are printable ASCII; anything else (whitespace, control,
    // invisible format and bidi characters) can render as a different
    // destination than the stored bytes.
    if !value.chars().all(|c| c.is_ascii_graphic()) {
        return false;
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@')
}

#[cfg(test)]
mod tests;
