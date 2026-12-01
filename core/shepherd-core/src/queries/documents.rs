use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::error::DomainError;
use crate::model::{
    ActorId, Document, DocumentId, DocumentKind, DocumentOwnerKind, DocumentRevision,
    DocumentRevisionId, ProjectId, Revision, revision_number_from_stored,
};
use crate::storage::StorageError;
use crate::storage::rows::{parse_ts, parse_uuid};

pub(crate) const DOCUMENT_COLUMNS: &str = "id, revision, created_at, updated_at, project_id, owner_kind, \
     owner_id, kind, title, latest_revision_id";

pub(crate) fn document_from_row(row: &SqliteRow) -> Result<Document, DomainError> {
    let id: String = row.try_get("id")?;
    let revision: i64 = row.try_get("revision")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;
    let project_id: String = row.try_get("project_id")?;
    let owner_kind: String = row.try_get("owner_kind")?;
    let owner_id: String = row.try_get("owner_id")?;
    let kind: String = row.try_get("kind")?;
    let title: String = row.try_get("title")?;
    let latest_revision_id: String = row.try_get("latest_revision_id")?;
    Ok(Document {
        id: DocumentId::from_uuid(parse_uuid("documents.id", &id)?),
        revision: Revision::from_stored("documents.revision", revision)?,
        created_at: parse_ts("documents.created_at", &created_at)?,
        updated_at: parse_ts("documents.updated_at", &updated_at)?,
        project_id: ProjectId::from_uuid(parse_uuid("documents.project_id", &project_id)?),
        owner_kind: DocumentOwnerKind::parse(&owner_kind)
            .ok_or_else(|| StorageError::Corrupt(format!("documents.owner_kind: {owner_kind}")))?,
        owner_id: parse_uuid("documents.owner_id", &owner_id)?,
        kind: DocumentKind::parse(&kind)
            .ok_or_else(|| StorageError::Corrupt(format!("documents.kind: {kind}")))?,
        title,
        latest_revision_id: DocumentRevisionId::from_uuid(parse_uuid(
            "documents.latest_revision_id",
            &latest_revision_id,
        )?),
    })
}

pub(crate) const REVISION_COLUMNS: &str =
    "id, document_id, number, body, links, actor_id, created_at";

pub(crate) fn revision_from_row(row: &SqliteRow) -> Result<DocumentRevision, DomainError> {
    let id: String = row.try_get("id")?;
    let document_id: String = row.try_get("document_id")?;
    let number: i64 = row.try_get("number")?;
    let number = revision_number_from_stored(number)
        .ok_or_else(|| StorageError::Corrupt(format!("document_revisions.number: {number}")))?;
    let body: String = row.try_get("body")?;
    let links: String = row.try_get("links")?;
    let actor_id: String = row.try_get("actor_id")?;
    let created_at: String = row.try_get("created_at")?;
    Ok(DocumentRevision {
        id: DocumentRevisionId::from_uuid(parse_uuid("document_revisions.id", &id)?),
        document_id: DocumentId::from_uuid(parse_uuid(
            "document_revisions.document_id",
            &document_id,
        )?),
        number,
        body,
        links: serde_json::from_str(&links)
            .map_err(|err| StorageError::Corrupt(format!("document_revisions.links: {err}")))?,
        actor_id: ActorId::from_uuid(parse_uuid("document_revisions.actor_id", &actor_id)?),
        created_at: parse_ts("document_revisions.created_at", &created_at)?,
    })
}
