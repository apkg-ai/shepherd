//! `shepherd api <operationId>`: one subcommand per served operation, grouped like the contract tags.

pub mod args;
pub mod claims;
mod dependencies;
pub mod documents;
mod epics;
mod history;
mod identity;
mod portability;
mod projects;
pub mod reviews;
mod task_types;
pub mod tasks;

use clap::Subcommand;

use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum Op {
    #[command(flatten)]
    Identity(identity::IdentityOps),
    #[command(flatten)]
    Projects(projects::ProjectOps),
    #[command(flatten)]
    Portability(portability::PortabilityOps),
    #[command(flatten)]
    Epics(epics::EpicOps),
    #[command(flatten)]
    Tasks(tasks::TaskOps),
    #[command(flatten)]
    TaskTypes(task_types::TaskTypeOps),
    #[command(flatten)]
    Dependencies(dependencies::DependencyOps),
    #[command(flatten)]
    Claims(claims::ClaimOps),
    #[command(flatten)]
    Documents(documents::DocumentOps),
    #[command(flatten)]
    Reviews(reviews::ReviewOps),
    #[command(flatten)]
    History(history::HistoryOps),
}

impl Op {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        match self {
            Self::Identity(op) => op.run(cx).await,
            Self::Projects(op) => op.run(cx).await,
            Self::Portability(op) => op.run(cx).await,
            Self::Epics(op) => op.run(cx).await,
            Self::Tasks(op) => op.run(cx).await,
            Self::TaskTypes(op) => op.run(cx).await,
            Self::Dependencies(op) => op.run(cx).await,
            Self::Claims(op) => op.run(cx).await,
            Self::Documents(op) => op.run(cx).await,
            Self::Reviews(op) => op.run(cx).await,
            Self::History(op) => op.run(cx).await,
        }
    }
}
