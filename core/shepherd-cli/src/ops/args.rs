//! Flag groups shared by the operations: paging, request bodies and protocol headers.

use std::io::Read;
use std::path::PathBuf;

use clap::Args;
use serde::de::DeserializeOwned;
use serde_json::Value;
use shepherd_client::CallOptions;
use uuid::Uuid;

use crate::exit::Failure;
use crate::secrets::read_lease;

/// Parses a contract enum from its wire spelling, e.g. `--status in_progress`.
pub fn wire<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    serde_json::from_value(Value::String(raw.to_owned()))
        .map_err(|_| format!("`{raw}` is not one of the contract's values"))
}

#[derive(Args, Debug)]
pub struct Page {
    /// Cursor from the previous page's next_cursor.
    #[arg(long)]
    pub cursor: Option<String>,

    /// Items per page.
    #[arg(long)]
    pub limit: Option<i32>,
}

#[derive(Args, Debug)]
pub struct Body {
    /// JSON request body: a file path, or - for stdin.
    #[arg(long, value_name = "PATH")]
    pub body_file: PathBuf,
}

impl Body {
    pub fn read<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        let source = self.body_file.display();
        let raw = if self.body_file.as_os_str() == "-" {
            let mut raw = String::new();
            std::io::stdin()
                .read_to_string(&mut raw)
                .map(|_| raw)
                .map_err(|err| Failure::Usage(format!("body from stdin: {err}")))?
        } else {
            std::fs::read_to_string(&self.body_file)
                .map_err(|err| Failure::Usage(format!("body file {source}: {err}")))?
        };
        parse(&raw).map_err(|detail| Failure::Usage(format!("body {source}: {detail}")))
    }
}

/// The generated types ignore unknown keys, so a typo would vanish instead of reaching the daemon's 422.
fn parse<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    let mut unknown = Vec::new();
    let mut json = serde_json::Deserializer::from_str(raw);
    let body = serde_ignored::deserialize(&mut json, |path| {
        unknown.push(format!("`{}`", dotted(&path)))
    })
    .and_then(|body| json.end().map(|()| body))
    .map_err(|err| err.to_string())?;
    if unknown.is_empty() {
        Ok(body)
    } else {
        Err(format!("not in the contract: {}", unknown.join(", ")))
    }
}

/// The JSON path as written in the body: Option and newtype hops are not keys.
fn dotted(path: &serde_ignored::Path) -> String {
    use serde_ignored::Path;
    match path {
        Path::Root => String::new(),
        Path::Map { parent, key } => match dotted(parent) {
            prefix if prefix.is_empty() => key.clone(),
            prefix => format!("{prefix}.{key}"),
        },
        Path::Seq { parent, index } => format!("{}[{index}]", dotted(parent)),
        Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => dotted(parent),
    }
}

#[derive(Args, Debug)]
pub struct Keyed {
    /// UUID naming this intent; repeat it verbatim to retry the same command.
    #[arg(long)]
    pub idempotency_key: Option<Uuid>,
}

impl Keyed {
    pub fn opts(&self) -> CallOptions {
        CallOptions {
            idempotency_key: self.idempotency_key,
            ..CallOptions::default()
        }
    }
}

#[derive(Args, Debug)]
pub struct Guarded {
    /// Revision this change was based on; a newer stored revision rejects it.
    #[arg(long)]
    pub if_match: Option<u64>,

    #[command(flatten)]
    pub keyed: Keyed,
}

impl Guarded {
    pub fn opts(&self) -> CallOptions {
        CallOptions {
            if_match: self.if_match,
            ..self.keyed.opts()
        }
    }
}

#[derive(Args, Debug)]
pub struct Leased {
    /// Lease file written by `claimTask --save-lease`; supplies X-Lease-Token.
    #[arg(long)]
    pub lease_file: Option<PathBuf>,
}

impl Leased {
    pub fn apply(&self, opts: CallOptions) -> Result<CallOptions, Failure> {
        let Some(path) = &self.lease_file else {
            return Ok(opts);
        };
        Ok(CallOptions {
            lease_token: Some(read_lease(path)?.lease_token),
            ..opts
        })
    }
}

#[cfg(test)]
mod tests;
