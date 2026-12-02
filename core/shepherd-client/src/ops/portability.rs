use std::path::Path;

use reqwest::Method;
use uuid::Uuid;

use crate::transport::{JSON, OpKind, Streamed};
use crate::{ByteStream, CallOptions, Client, Error};

impl Client {
    /// Streams the project's ExportDocument; see [`ByteStream`].
    pub async fn export_project(&self, project_id: Uuid) -> Result<ByteStream, Error> {
        let path = format!("/api/v1/projects/{project_id}/export");
        let response = self
            .transport
            .open_stream(Streamed::get(&path, JSON))
            .await?;
        Ok(ByteStream::new(response))
    }

    /// Uploads the ExportDocument in `file` and streams the ImportResult. A keyed retry
    /// sends the file again, so it must be a regular file.
    pub async fn import_project(
        &self,
        file: &Path,
        opts: &CallOptions,
    ) -> Result<ByteStream, Error> {
        let response = self
            .transport
            .open_stream(Streamed {
                method: Method::POST,
                upload: Some(file),
                opts,
                kind: OpKind::Mutation,
                ..Streamed::get("/api/v1/imports", JSON)
            })
            .await?;
        Ok(ByteStream::new(response))
    }
}
