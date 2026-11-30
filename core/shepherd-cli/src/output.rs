use std::io::{self, Write};

use serde_json::Value;

use crate::context::{Context, Reply};
use crate::events;
use crate::exit::Failure;
use crate::render;

const REREAD: &str = "Read the resource again before retrying.";

pub async fn emit(reply: Reply, cx: &mut Context, json: bool) -> Result<(), Failure> {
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
    }
}

fn print(value: &Value, json: bool) -> Result<(), Failure> {
    let text = if json {
        value.to_string()
    } else {
        render::human(value)
    };
    stdout_line(&text).map(|_| ())
}

/// Writes one line to stdout; `false` once the reader has gone (a closed pipe is not an error).
pub fn stdout_line(text: &str) -> Result<bool, Failure> {
    let mut out = io::stdout().lock();
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(err) => Err(Failure::Unsaved(format!(
            "the command ran, but stdout failed: {err}. {REREAD}"
        ))),
    }
}
