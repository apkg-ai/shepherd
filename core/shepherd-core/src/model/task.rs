use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::project::ReviewPolicy;
use super::{EpicId, LifecycleRecord, ProjectId, Revision, resource_status, typed_uuid};

typed_uuid!(TaskId);
resource_status!(TaskStatus);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskPhase {
    Planning,
    PlanReview,
    Execution,
    WorkReview,
    Complete,
}

impl TaskPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskPhase::Planning => "planning",
            TaskPhase::PlanReview => "plan_review",
            TaskPhase::Execution => "execution",
            TaskPhase::WorkReview => "work_review",
            TaskPhase::Complete => "complete",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "planning" => Some(TaskPhase::Planning),
            "plan_review" => Some(TaskPhase::PlanReview),
            "execution" => Some(TaskPhase::Execution),
            "work_review" => Some(TaskPhase::WorkReview),
            "complete" => Some(TaskPhase::Complete),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    #[serde(with = "super::claim::serde_task_id")]
    pub id: TaskId,
    #[serde(with = "super::content::serde_revision")]
    pub revision: Revision,
    #[serde(with = "super::claim::serde_datetime")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "super::claim::serde_datetime")]
    pub updated_at: DateTime<Utc>,
    #[serde(with = "super::content::serde_project_id")]
    pub project_id: ProjectId,
    #[serde(with = "super::epic::serde_epic_id")]
    pub epic_id: EpicId,
    pub title: String,
    pub description: String,
    pub type_key: String,
    pub status: TaskStatus,
    pub phase: TaskPhase,
    pub planning_required: bool,
    pub plan_review: ReviewPolicy,
    pub work_review: ReviewPolicy,
    pub archived: bool,
    pub attempt_count: i64,
    pub block: Option<LifecycleRecord>,
    pub waiver: Option<LifecycleRecord>,
    pub archive: Option<LifecycleRecord>,
    pub cancellation: Option<LifecycleRecord>,
}

#[derive(Debug, Clone, Default)]
pub struct TaskCreate {
    pub title: String,
    pub description: Option<String>,
    pub type_key: String,
    pub planning_required: Option<bool>,
    pub plan_review: Option<ReviewPolicy>,
    pub work_review: Option<ReviewPolicy>,
}

#[derive(Debug, Clone, Default)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub type_key: Option<String>,
    pub planning_required: Option<bool>,
    pub plan_review: Option<ReviewPolicy>,
    pub work_review: Option<ReviewPolicy>,
}

impl TaskPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.type_key.is_none()
            && self.planning_required.is_none()
            && self.plan_review.is_none()
            && self.work_review.is_none()
    }
}

#[cfg(test)]
mod tests;
