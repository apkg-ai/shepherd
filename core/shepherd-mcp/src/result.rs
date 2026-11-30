use rmcp::model::CallToolResult;
use serde_json::{Value, json};
use shepherd_client::Error;

use crate::catalog::{Effect, Entry};

const UNREADABLE: &str = "The daemon accepted the command but its reply could not be read; read the resource again before retrying.";

/// Why a tool call did not succeed. Every variant reaches the model as an `isError` result.
#[derive(Debug)]
pub enum Failure {
    /// Refused locally; no request was sent.
    Refused(String),
    Client(Error),
}

impl From<Error> for Failure {
    fn from(err: Error) -> Self {
        Self::Client(err)
    }
}

/// The REST response as structured content, with its JSON as text.
pub fn success(response: Value) -> CallToolResult {
    CallToolResult::structured(response)
}

pub fn failure(failure: Failure, entry: &Entry) -> CallToolResult {
    CallToolResult::structured_error(match failure {
        Failure::Refused(detail) => json!({
            "code": "client_usage",
            "detail": detail,
            "unknown_outcome": false,
        }),
        Failure::Client(Error::Api(problem)) => {
            serde_json::to_value(problem).expect("problems serialize")
        }
        Failure::Client(err @ Error::Transport { .. }) => json!({
            "code": err.code(),
            "detail": format!("{err}. {}", retry(entry)),
            "unknown_outcome": true,
        }),
        Failure::Client(err @ Error::Decode { status, .. }) if (200..300).contains(&status) => {
            json!({
                "code": err.code(),
                "detail": format!("{err}. {UNREADABLE}"),
                "unknown_outcome": false,
            })
        }
        Failure::Client(err) => json!({
            "code": err.code(),
            "detail": err.to_string(),
            "unknown_outcome": err.unknown_outcome(),
        }),
    })
}

fn retry(entry: &Entry) -> &'static str {
    match (entry.effect, entry.replays) {
        (Effect::Read, _) => "Reading is safe to repeat.",
        (_, true) => {
            "The command may have run: repeat this call with the same idempotency_key and arguments, and the daemon returns the stored result instead of running it twice."
        }
        (_, false) => {
            "The command may have run, and it does not replay a stored result yet (#99): read the resource to see whether it took effect before repeating it."
        }
    }
}

#[cfg(test)]
mod tests;
