use std::path::PathBuf;

use clap::Subcommand;
use uuid::Uuid;

use super::args::Keyed;
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum PortabilityOps {
    /// Export a project as one JSON document, to --output or, with --json, to stdout.
    #[command(name = "exportProject")]
    ExportProject {
        #[arg(long)]
        project_id: Uuid,
    },
    /// Import an exported document as a new project you own.
    #[command(name = "importProject")]
    ImportProject {
        /// The export document; a retry sends the file again, so stdin is not accepted.
        #[arg(long, value_name = "PATH")]
        body_file: PathBuf,
        #[command(flatten)]
        keyed: Keyed,
    },
}

impl PortabilityOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        match self {
            Self::ExportProject { project_id } => {
                cx.require_stream_target("exportProject")?;
                let body = cx.client.export_project(project_id).await?;
                Ok(Reply::Export(Box::new(body)))
            }
            Self::ImportProject { body_file, keyed } => {
                cx.require_stream_target("importProject")?;
                if body_file.as_os_str() == "-" {
                    return Err(Failure::Usage(
                        "importProject sends its body again on a retry: name a file, not -".into(),
                    ));
                }
                let body = cx.client.import_project(&body_file, &keyed.opts()).await?;
                Ok(Reply::Import(Box::new(body)))
            }
        }
    }
}
