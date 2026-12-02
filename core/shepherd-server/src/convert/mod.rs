pub(crate) mod content;
pub(crate) mod errors;
pub(crate) mod hierarchy;
pub(crate) mod portability;
pub(crate) mod work;

use serde::Serialize;
use shepherd_core::commands::CommandContext;
use shepherd_core::model::{Actor as CoreActor, ActorKind, CommandId, canonical_request_hash};
use shepherd_core::queries::{ListParams, Page};
use shepherd_core::storage::Store;
use uuid::Uuid;

use crate::generated::types as wire;
use crate::middleware::current_context;

// Contract integers are int32. Core caps revisions at that maximum and
// counters stay far below it; saturating beats wrapping negative regardless.
pub(crate) fn int32(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub(crate) fn request_id() -> Uuid {
    current_context().0.request_id
}

pub(crate) fn wire_actor(actor: &CoreActor) -> wire::Actor {
    wire::Actor {
        id: actor.id.as_uuid(),
        kind: match actor.kind {
            ActorKind::Human => wire::ActorKind::Human,
            ActorKind::Agent => wire::ActorKind::Agent,
        },
        label: actor.label.clone(),
        revoked: actor.revoked,
    }
}

pub(crate) fn command_context(
    actor: &CoreActor,
    idempotency_key: Uuid,
    expected_revision: Option<i64>,
    request_hash: Option<String>,
    store: &Store,
) -> CommandContext {
    CommandContext {
        actor: actor.clone(),
        // Ordering only; the command reads its own time under the write lock.
        command_id: CommandId::generate(store.clock().now()),
        idempotency_key,
        request_hash,
        expected_revision,
    }
}

/// Canonical replay hash over the actual request (plan/07: stored method,
/// normalized path and canonical parsed JSON must match on replay).
pub(crate) fn request_hash(method: &str, path: &str, body: &impl Serialize) -> String {
    let value = serde_json::to_value(body).expect("wire body serializes");
    canonical_request_hash(method, path, &value)
}

/// Shared query-parameter mapping for list operations. Negative limits are
/// unreachable past the generated validation (minimum: 1); 0 falls to
/// effective_limit's range error.
pub(crate) fn list_params(
    cursor: Option<String>,
    limit: Option<i32>,
    include_archived: Option<bool>,
) -> ListParams {
    ListParams {
        limit: limit.map(|value| u32::try_from(value).unwrap_or(0)),
        cursor,
        include_archived: include_archived.unwrap_or(false),
    }
}

/// Shared pagination mapping: every wire PageX is one constructor over this.
pub(crate) fn page<T, W>(page: Page<T>, map: impl FnMut(T) -> W) -> (Vec<W>, Option<String>) {
    (page.items.into_iter().map(map).collect(), page.next_cursor)
}
