//! Streamed results: exportProject's document and importProject's id map, written as they arrive.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;
use shepherd_client::ByteStream;
use uuid::Uuid;

use crate::context::Context;
use crate::exit::Failure;
use crate::output::{print, write_stdout};
use crate::secrets::Interrupted;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Export,
    Import,
}

impl Kind {
    fn ran(self) -> &'static str {
        match self {
            Self::Export => "the export ran",
            Self::Import => "the import ran",
        }
    }

    fn again(self) -> &'static str {
        match self {
            Self::Export => "Export the project again.",
            Self::Import => {
                "Repeat the import with the same --idempotency-key to get its result again."
            }
        }
    }
}

#[derive(Deserialize)]
struct Imported {
    project_id: Uuid,
}

pub async fn forward(kind: Kind, mut body: ByteStream, cx: &mut Context) -> Result<(), Failure> {
    let Some(file) = cx.take_output() else {
        return to_stdout(&mut body)
            .await
            .map_err(|err| failure(kind, "stdout", err));
    };
    let path = file
        .stream_into(&mut body)
        .await
        .map_err(|err| failure(kind, "--output", err))?;
    if kind == Kind::Import && !cx.json() {
        let project_id = read_project_id(&path)?;
        print(&json!({ "project_id": project_id }), false)?;
    }
    Ok(())
}

async fn to_stdout(body: &mut ByteStream) -> Result<(), Interrupted> {
    while let Some(chunk) = body.next_chunk().await.map_err(Interrupted::Source)? {
        if !write_stdout(&chunk).map_err(|err| Interrupted::Sink(err.to_string()))? {
            return Ok(());
        }
    }
    write_stdout(b"\n")
        .map(|_| ())
        .map_err(|err| Interrupted::Sink(err.to_string()))
}

/// Streams the reply without holding it, so the id map is skipped rather than loaded.
fn read_project_id(path: &Path) -> Result<Uuid, Failure> {
    let unreadable = |err: &dyn std::fmt::Display| {
        Failure::Unsaved(format!(
            "the import ran and {} holds its result, but it could not be read back: {err}",
            path.display()
        ))
    };
    let file = File::open(path).map_err(|err| unreadable(&err))?;
    serde_json::from_reader::<_, Imported>(BufReader::new(file))
        .map(|imported| imported.project_id)
        .map_err(|err| unreadable(&err))
}

fn failure(kind: Kind, target: &str, err: Interrupted) -> Failure {
    match err {
        Interrupted::Source(err) => Failure::Client(err),
        Interrupted::Sink(detail) => Failure::Unsaved(format!(
            "{}, but {target} failed: {detail}. {}",
            kind.ran(),
            kind.again()
        )),
    }
}
