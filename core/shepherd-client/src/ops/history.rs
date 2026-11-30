use uuid::Uuid;

use crate::{Client, Error, EventStream, ListHistoryQuery, types};

impl Client {
    pub async fn list_history(
        &self,
        project_id: Uuid,
        query: &ListHistoryQuery,
    ) -> Result<types::PageEvent, Error> {
        self.read(
            format!("/api/v1/projects/{project_id}/history"),
            query.pairs(),
        )
        .await
    }

    /// Opens the resumable SSE event stream; see [`EventStream`].
    pub async fn get_events(
        &self,
        project_id: Uuid,
        after: Option<String>,
    ) -> Result<EventStream, Error> {
        EventStream::connect(
            self.transport.clone(),
            format!("/api/v1/projects/{project_id}/events"),
            after,
        )
        .await
    }
}
