use std::io::Write;

use serde_json::{Value, json};
use shepherd_client::Error;

/// Remove the replay caveat once hierarchy-family commands replay (#99).
const UNKNOWN_OUTCOME: &str = "The command may have run. Re-run it with the same --idempotency-key; project, goal, epic, task, task type, dependency and plan-selection commands do not replay yet, so check their state first.";
const UNREADABLE: &str = "The daemon accepted the command but its reply could not be read; read the resource again before retrying.";

/// Why a command did not succeed; each maps to one exit code of the plan/09 table.
#[derive(Debug)]
pub enum Failure {
    Client(Error),
    /// Rejected locally; no request was sent.
    Usage(String),
    /// The event stream cannot replay from its cursor: refetch, then reconnect from `cursor`.
    Resync {
        cursor: Option<String>,
        reason: String,
    },
}

impl From<Error> for Failure {
    fn from(err: Error) -> Self {
        Self::Client(err)
    }
}

impl Failure {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) | Self::Client(Error::Usage { .. }) => 2,
            Self::Resync { .. } => 5,
            Self::Client(Error::Transport { .. } | Error::Decode { .. }) => 6,
            Self::Client(err @ Error::Api(_)) => match err.status().unwrap_or(500) {
                401 | 403 => 3,
                404 => 4,
                409 | 412 => 5,
                500.. => 7,
                _ => 2,
            },
        }
    }

    pub fn report(&self, json: bool, err: &mut impl Write) {
        let _ = if json {
            writeln!(err, "{}", self.to_json())
        } else {
            writeln!(err, "error: {}", self.message())
        };
    }

    fn to_json(&self) -> Value {
        match self {
            Self::Client(Error::Api(problem)) => {
                serde_json::to_value(problem).expect("problems serialize")
            }
            Self::Client(err) => json!({
                "code": err.code(),
                "detail": err.to_string(),
                "unknown_outcome": err.unknown_outcome(),
            }),
            Self::Usage(detail) => json!({
                "code": "client_usage",
                "detail": detail,
                "unknown_outcome": false,
            }),
            Self::Resync { cursor, reason } => json!({
                "code": "resync_required",
                "cursor": cursor,
                "reason": reason,
            }),
        }
    }

    fn message(&self) -> String {
        match self {
            Self::Client(Error::Api(problem)) => format!(
                "{} {}: {} (request {})",
                problem.status, problem.code, problem.detail, problem.request_id
            ),
            Self::Client(err @ Error::Transport { .. }) => format!("{err}\n{UNKNOWN_OUTCOME}"),
            Self::Client(err @ Error::Decode { .. }) => format!("{err}\n{UNREADABLE}"),
            Self::Client(err) => err.to_string(),
            Self::Usage(detail) => detail.clone(),
            Self::Resync { cursor, reason } => format!(
                "resync required ({reason}): refetch the project, then reconnect with --after {}",
                cursor.as_deref().unwrap_or("<none>")
            ),
        }
    }
}

#[cfg(test)]
mod tests;
