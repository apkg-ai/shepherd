use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::claim::{serde_actor_id, serde_datetime, serde_task_id, serde_uuid, serde_uuid_vec};
use super::{ActorId, ClaimPhase, TaskId};
use crate::error::DomainError;

use super::content::{MAX_LINKS, validate_link_entry};

pub(crate) const SUMMARY_MAX_CHARS: usize = 10_000;
pub(crate) const FAILURE_REASON_MAX_CHARS: usize = 2_000;
pub(crate) const LEARNINGS_MAX_CHARS: usize = 4_000;
// Wire limit from plan/contracts ReportInput: maxItems on the revision array.
pub(crate) const MAX_DOCUMENT_REVISION_IDS: usize = 50;
// Contract patterns: no shell metacharacters, since agents paste ids into commands.
const CLIENT_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._:-]{0,39}$";
const CLIENT_SESSION_ID_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._:-]{0,199}$";
const CLIENT_MAX_BYTES: usize = 40;
const CLIENT_SESSION_ID_MAX_BYTES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionOutcome {
    #[serde(rename = "succeeded")]
    Succeeded,
    #[serde(rename = "failed")]
    Failed,
}

impl SessionOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionOutcome::Succeeded => "succeeded",
            SessionOutcome::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "succeeded" => Some(SessionOutcome::Succeeded),
            "failed" => Some(SessionOutcome::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    #[serde(with = "serde_uuid")]
    pub id: Uuid,
    #[serde(with = "serde_task_id")]
    pub task_id: TaskId,
    #[serde(with = "serde_uuid")]
    pub claim_id: Uuid,
    #[serde(with = "serde_actor_id")]
    pub actor_id: ActorId,
    pub phase: ClaimPhase,
    #[serde(with = "serde_datetime")]
    pub started_at: DateTime<Utc>,
    #[serde(with = "serde_datetime")]
    pub ended_at: DateTime<Utc>,
    pub outcome: SessionOutcome,
    pub summary: String,
    pub failure_reason: String,
    pub pull_request_url: String,
    pub client: String,
    pub client_session_id: String,
    pub learnings: String,
    #[serde(with = "serde_uuid_vec")]
    pub document_revision_ids: Vec<Uuid>,
    pub links: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learning {
    #[serde(with = "serde_uuid")]
    pub session_id: Uuid,
    #[serde(with = "serde_task_id")]
    pub task_id: TaskId,
    #[serde(with = "serde_actor_id")]
    pub actor_id: ActorId,
    #[serde(with = "serde_datetime")]
    pub recorded_at: DateTime<Utc>,
    pub body: String,
}

pub struct ReportInput {
    pub outcome: SessionOutcome,
    pub summary: String,
    pub failure_reason: String,
    pub pull_request_url: Option<String>,
    pub client: Option<String>,
    pub client_session_id: Option<String>,
    pub learnings: Option<String>,
    pub document_revision_ids: Vec<Uuid>,
    pub links: serde_json::Value,
}

pub(crate) fn validate_report_input(input: &ReportInput) -> Result<(), DomainError> {
    super::validate_long_text("summary", &input.summary, SUMMARY_MAX_CHARS)?;
    if input.summary.trim().is_empty() {
        return Err(DomainError::Validation {
            field: "summary",
            message: "must not be blank".into(),
        });
    }
    match input.outcome {
        SessionOutcome::Failed => {
            let trimmed = input.failure_reason.trim();
            if trimmed.is_empty() {
                return Err(DomainError::Validation {
                    field: "failure_reason",
                    message: "must not be blank for failed reports".into(),
                });
            }
            super::validate_long_text(
                "failure_reason",
                &input.failure_reason,
                FAILURE_REASON_MAX_CHARS,
            )?;
        }
        SessionOutcome::Succeeded => {
            if !input.failure_reason.is_empty() {
                return Err(DomainError::Validation {
                    field: "failure_reason",
                    message: "must be empty for successful reports".into(),
                });
            }
        }
    }
    if let Some(learnings) = input.learnings.as_deref().filter(|value| !value.is_empty()) {
        super::validate_long_text("learnings", learnings, LEARNINGS_MAX_CHARS)?;
        if learnings.trim().is_empty() {
            return Err(DomainError::Validation {
                field: "learnings",
                message: "must not be blank".into(),
            });
        }
    }
    if let Some(url) = input
        .pull_request_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        validate_link_entry("pull_request_url", url)?;
    }
    if input.document_revision_ids.len() > MAX_DOCUMENT_REVISION_IDS {
        return Err(DomainError::Validation {
            field: "document_revision_ids",
            message: format!("must contain at most {MAX_DOCUMENT_REVISION_IDS} entries"),
        });
    }
    match input.links.as_array() {
        Some(links) => {
            if links.len() > MAX_LINKS {
                return Err(DomainError::Validation {
                    field: "links",
                    message: format!("must contain at most {MAX_LINKS} entries"),
                });
            }
            for link in links {
                let Some(value) = link.as_str() else {
                    return Err(DomainError::Validation {
                        field: "links",
                        message: "each entry must be a string".into(),
                    });
                };
                validate_link_entry("links", value)?;
            }
        }
        None => {
            return Err(DomainError::Validation {
                field: "links",
                message: "must be a JSON array".into(),
            });
        }
    }
    // Empty means absent, as with pull_request_url; both or neither.
    let client = input.client.as_deref().filter(|value| !value.is_empty());
    let client_session_id = input
        .client_session_id
        .as_deref()
        .filter(|value| !value.is_empty());
    match (client, client_session_id) {
        (Some(client), Some(client_session_id)) => {
            validate_client_pattern("client", client, CLIENT_MAX_BYTES, CLIENT_PATTERN)?;
            validate_client_pattern(
                "client_session_id",
                client_session_id,
                CLIENT_SESSION_ID_MAX_BYTES,
                CLIENT_SESSION_ID_PATTERN,
            )?;
        }
        (Some(_), None) => {
            return Err(DomainError::Validation {
                field: "client_session_id",
                message: "must be provided with client".into(),
            });
        }
        (None, Some(_)) => {
            return Err(DomainError::Validation {
                field: "client",
                message: "must be provided with client_session_id".into(),
            });
        }
        (None, None) => {}
    }
    Ok(())
}

// Hand-checked like validate_type_key; ASCII only, so bytes are characters.
fn validate_client_pattern(
    field: &'static str,
    value: &str,
    max_bytes: usize,
    pattern: &str,
) -> Result<(), DomainError> {
    let bytes = value.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= max_bytes
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'.' | b'_' | b':' | b'-'));
    if valid {
        Ok(())
    } else {
        Err(DomainError::Validation {
            field,
            message: format!("must match {pattern}"),
        })
    }
}

#[cfg(test)]
mod tests;
