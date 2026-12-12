use std::io::{self, Write};

use serde_json::Value;

use crate::context::{Context, Reply};
use crate::events;
use crate::exit::Failure;
use crate::render;
use crate::streamed::{self, Kind};

const REREAD: &str = "Read the resource again before retrying.";

pub async fn emit(reply: Reply, cx: &mut Context) -> Result<(), Failure> {
    let json = cx.json();
    match reply {
        Reply::Result(value) => match cx.take_output() {
            Some(file) => {
                let mut bytes = serde_json::to_vec_pretty(&value).expect("JSON values serialize");
                bytes.push(b'\n');
                file.fill(&bytes).map_err(|detail| {
                    Failure::Unsaved(format!(
                        "the command ran, but --output failed: {detail}. {REREAD}"
                    ))
                })
            }
            None => print(&value, json),
        },
        Reply::Remainder(value) => print(&value, json),
        Reply::Events(stream) => events::forward(*stream).await,
        Reply::Export(body) => streamed::forward(Kind::Export, *body, cx).await,
        Reply::Import(body) => streamed::forward(Kind::Import, *body, cx).await,
    }
}

pub fn print(value: &Value, json: bool) -> Result<(), Failure> {
    let text = if json {
        value.to_string()
    } else {
        render::human(value)
    };
    stdout_line(&text).map(|_| ())
}

/// Writes one line to stdout; `false` once the reader has gone.
pub fn stdout_line(text: &str) -> Result<bool, Failure> {
    write_stdout(format!("{text}\n").as_bytes()).map_err(|err| {
        Failure::Unsaved(format!(
            "the command ran, but stdout failed: {err}. {REREAD}"
        ))
    })
}

/// `false` once the reader has gone: a closed pipe is not an error.
pub fn write_stdout(bytes: &[u8]) -> io::Result<bool> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(err) => Err(err),
    }
}
