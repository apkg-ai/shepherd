use serde::Serialize;
use serde_json::Value;
use shepherd_client::{ByteStream, Client, EventStream};

use crate::cli::Global;
use crate::exit::Failure;
use crate::secrets::Reserved;

/// What a command needs: the authenticated client, the reserved --output file and the output mode.
pub struct Context {
    pub client: Client,
    output: Option<Reserved>,
    json: bool,
}

/// A successful response, routed by `output::emit`.
pub enum Reply {
    /// The whole response; written to --output when given.
    Result(Value),
    /// What remains after the secret went to its protected file; always stdout.
    Remainder(Value),
    Events(Box<EventStream>),
    /// exportProject's document, streamed to --output or, with --json, to stdout.
    Export(Box<ByteStream>),
    /// importProject's result, streamed like an export; human mode then prints its project_id.
    Import(Box<ByteStream>),
}

impl Reply {
    pub fn of(value: impl Serialize) -> Result<Self, Failure> {
        Ok(Self::Result(to_json(value)))
    }

    pub fn remainder(value: impl Serialize) -> Result<Self, Failure> {
        Ok(Self::Remainder(to_json(value)))
    }
}

fn to_json(value: impl Serialize) -> Value {
    serde_json::to_value(value).expect("contract models serialize")
}

impl Context {
    /// Builds the client, then reserves --output so an existing path fails before any request.
    pub fn new(global: &Global) -> Result<Self, Failure> {
        let token_file = global.token_file.as_deref().ok_or_else(|| {
            Failure::Usage("pass --token-file PATH or set SHEPHERD_TOKEN_FILE".into())
        })?;
        let client = Client::from_token_file(&global.url, token_file)?;
        let output = global.output.as_deref().map(Reserved::create).transpose()?;
        Ok(Self {
            client,
            output,
            json: global.json,
        })
    }

    pub fn json(&self) -> bool {
        self.json
    }

    /// A streamed result is too large for the terminal, so it needs a file or --json before the request.
    pub fn require_stream_target(&self, operation: &str) -> Result<(), Failure> {
        if self.output.is_some() || self.json {
            return Ok(());
        }
        Err(Failure::Usage(format!(
            "{operation} streams its result: name a new file with --output PATH, or pass --json for stdout"
        )))
    }

    /// Credential operations write their secret only to --output.
    pub fn secret_output(&mut self, operation: &str) -> Result<Reserved, Failure> {
        self.output.take().ok_or_else(|| {
            Failure::Usage(format!(
                "{operation} returns a credential: name a new file with --output PATH"
            ))
        })
    }

    pub fn take_output(&mut self) -> Option<Reserved> {
        self.output.take()
    }

    pub fn has_output(&self) -> bool {
        self.output.is_some()
    }
}
