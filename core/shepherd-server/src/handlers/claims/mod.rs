pub(crate) mod leases;
pub(crate) mod sessions;
pub(crate) mod work;

use shepherd_core::error::DomainError;
use shepherd_core::model::{Actor, ProjectId, TaskId};
use shepherd_core::storage::Store;

use crate::convert::work as convert_work;
use crate::generated::types as wire;

pub(crate) async fn context_body(
    store: &Store,
    project: ProjectId,
    task: TaskId,
    principal: &Actor,
) -> Result<wire::ContextBundle, DomainError> {
    let bundle = store.get_task_context(&project, &task, principal).await?;
    Ok(convert_work::context_bundle(bundle))
}
