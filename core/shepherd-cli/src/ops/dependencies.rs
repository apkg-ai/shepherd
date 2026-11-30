use clap::Subcommand;
use shepherd_client::ListDependenciesQuery;
use shepherd_client::types::DependencyLevel;
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Page, wire};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum DependencyOps {
    /// List dependency edges, optionally within one goal or epic.
    #[command(name = "listDependencies")]
    ListDependencies {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long, value_parser = wire::<DependencyLevel>)]
        level: Option<DependencyLevel>,
        #[arg(long)]
        scope_id: Option<Uuid>,
    },
    /// Add a dependency edge; cycles are rejected.
    #[command(name = "createDependency")]
    CreateDependency {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Remove a dependency edge.
    #[command(name = "deleteDependency")]
    DeleteDependency {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        dependency_id: Uuid,
        #[command(flatten)]
        guarded: Guarded,
    },
}

impl DependencyOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListDependencies {
                project_id,
                page,
                level,
                scope_id,
            } => Reply::of(
                client
                    .list_dependencies(
                        project_id,
                        &ListDependenciesQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            level,
                            scope_id,
                        },
                    )
                    .await?,
            ),
            Self::CreateDependency {
                project_id,
                body,
                keyed,
            } => Reply::of(
                client
                    .create_dependency(project_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
            Self::DeleteDependency {
                project_id,
                dependency_id,
                guarded,
            } => Reply::of(
                client
                    .delete_dependency(project_id, dependency_id, &guarded.opts())
                    .await?,
            ),
        }
    }
}
