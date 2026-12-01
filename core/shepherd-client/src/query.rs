//! Query-string parameters of the list operations.

use uuid::Uuid;

use crate::types;

pub(crate) type Pair = (&'static str, String);

fn push(pairs: &mut Vec<Pair>, name: &'static str, value: Option<String>) {
    if let Some(value) = value {
        pairs.push((name, value));
    }
}

#[derive(Debug, Clone, Default)]
pub struct PageQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
}

impl PageQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListProjectsQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub include_archived: Option<bool>,
}

impl ListProjectsQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(
            &mut pairs,
            "include_archived",
            self.include_archived.map(|v| v.to_string()),
        );
        pairs
    }
}

pub type ListGoalsQuery = ListProjectsQuery;
pub type ListTaskTypesQuery = ListProjectsQuery;

#[derive(Debug, Clone, Default)]
pub struct ListEpicsQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub goal_id: Option<Uuid>,
    pub status: Option<types::EntityStatus>,
    pub include_archived: Option<bool>,
}

impl ListEpicsQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(&mut pairs, "goal_id", self.goal_id.map(|v| v.to_string()));
        push(
            &mut pairs,
            "status",
            self.status.as_ref().map(|v| v.as_str().into()),
        );
        push(
            &mut pairs,
            "include_archived",
            self.include_archived.map(|v| v.to_string()),
        );
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListTasksQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub epic_id: Option<Uuid>,
    pub status: Option<types::EntityStatus>,
    pub phase: Option<types::TaskPhase>,
    pub type_key: Option<String>,
    pub include_archived: Option<bool>,
}

impl ListTasksQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(&mut pairs, "epic_id", self.epic_id.map(|v| v.to_string()));
        push(
            &mut pairs,
            "status",
            self.status.as_ref().map(|v| v.as_str().into()),
        );
        push(
            &mut pairs,
            "phase",
            self.phase.as_ref().map(|v| v.as_str().into()),
        );
        push(&mut pairs, "type_key", self.type_key.clone());
        push(
            &mut pairs,
            "include_archived",
            self.include_archived.map(|v| v.to_string()),
        );
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListDependenciesQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub level: Option<types::DependencyLevel>,
    pub scope_id: Option<Uuid>,
}

impl ListDependenciesQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(
            &mut pairs,
            "level",
            self.level.as_ref().map(|v| v.as_str().into()),
        );
        push(&mut pairs, "scope_id", self.scope_id.map(|v| v.to_string()));
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListWorkQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub epic_id: Option<Uuid>,
    pub type_key: Option<String>,
}

impl ListWorkQuery {
    pub(crate) fn pairs(&self, phase: types::ClaimInputPhase) -> Vec<Pair> {
        let mut pairs = vec![("phase", phase.as_str().to_owned())];
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(&mut pairs, "epic_id", self.epic_id.map(|v| v.to_string()));
        push(&mut pairs, "type_key", self.type_key.clone());
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListClaimsQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub task_id: Option<Uuid>,
    pub active: Option<bool>,
}

impl ListClaimsQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(&mut pairs, "task_id", self.task_id.map(|v| v.to_string()));
        push(&mut pairs, "active", self.active.map(|v| v.to_string()));
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListDocumentsQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub owner_kind: Option<types::DocumentOwnerKind>,
    pub owner_id: Option<Uuid>,
    pub kind: Option<types::DocumentKind>,
}

impl ListDocumentsQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(
            &mut pairs,
            "owner_kind",
            self.owner_kind.as_ref().map(|v| v.as_str().into()),
        );
        push(&mut pairs, "owner_id", self.owner_id.map(|v| v.to_string()));
        push(
            &mut pairs,
            "kind",
            self.kind.as_ref().map(|v| v.as_str().into()),
        );
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListSubmissionsQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub task_id: Option<Uuid>,
    pub status: Option<types::SubmissionStatus>,
    pub kind: Option<types::SubmissionKind>,
    pub policy: Option<types::ReviewPolicy>,
}

impl ListSubmissionsQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(&mut pairs, "task_id", self.task_id.map(|v| v.to_string()));
        push(
            &mut pairs,
            "status",
            self.status.as_ref().map(|v| v.as_str().into()),
        );
        push(
            &mut pairs,
            "kind",
            self.kind.as_ref().map(|v| v.as_str().into()),
        );
        push(
            &mut pairs,
            "policy",
            self.policy.as_ref().map(|v| v.as_str().into()),
        );
        pairs
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListHistoryQuery {
    pub cursor: Option<String>,
    pub limit: Option<i32>,
    pub resource_id: Option<Uuid>,
}

impl ListHistoryQuery {
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let mut pairs = Vec::new();
        push(&mut pairs, "cursor", self.cursor.clone());
        push(&mut pairs, "limit", self.limit.map(|v| v.to_string()));
        push(
            &mut pairs,
            "resource_id",
            self.resource_id.map(|v| v.to_string()),
        );
        pairs
    }
}
