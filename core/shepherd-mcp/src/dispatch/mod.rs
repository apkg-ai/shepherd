//! One module per contract tag: each tool calls the typed client method the CLI calls.

mod claims;
mod dependencies;
mod documents;
mod epics;
mod history;
mod projects;
mod reviews;
mod tasks;

use serde::Serialize;
use serde_json::Value;
use shepherd_client::Client;

use crate::args::Args;
use crate::catalog::Op;
use crate::leases::Leases;
use crate::result::Failure;

pub async fn call(
    op: Op,
    client: &Client,
    leases: &Leases,
    args: &Args<'_>,
) -> Result<Value, Failure> {
    match op {
        Op::Projects(op) => projects::call(op, client, args).await,
        Op::Epics(op) => epics::call(op, client, args).await,
        Op::Tasks(op) => tasks::call(op, client, args).await,
        Op::Dependencies(op) => dependencies::call(op, client, args).await,
        Op::Claims(op) => claims::call(op, client, leases, args).await,
        Op::Documents(op) => documents::call(op, client, args).await,
        Op::Reviews(op) => reviews::call(op, client, leases, args).await,
        Op::History(op) => history::call(op, client, args).await,
    }
}

fn json(value: impl Serialize) -> Value {
    serde_json::to_value(value).expect("contract models serialize")
}
