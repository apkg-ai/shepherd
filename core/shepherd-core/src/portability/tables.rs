use std::sync::LazyLock;

/// Every table a portable project export reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Table {
    Projects,
    Goals,
    Epics,
    TaskTypes,
    Tasks,
    EpicDependencies,
    TaskDependencies,
    Documents,
    DocumentRevisions,
    Sessions,
    Submissions,
    Reviews,
    Actors,
    Events,
}

/// Columns that name an actor: the export carries each actor they reference.
pub(crate) const ACTOR_COLUMNS: &[(Table, &str)] = &[
    (Table::Projects, "archive_actor_id"),
    (Table::Goals, "archive_actor_id"),
    (Table::Epics, "block_actor_id"),
    (Table::Epics, "archive_actor_id"),
    (Table::Epics, "cancellation_actor_id"),
    (Table::Tasks, "block_actor_id"),
    (Table::Tasks, "waiver_actor_id"),
    (Table::Tasks, "archive_actor_id"),
    (Table::Tasks, "cancellation_actor_id"),
    (Table::DocumentRevisions, "actor_id"),
    (Table::Sessions, "actor_id"),
    (Table::Submissions, "producer_id"),
    (Table::Reviews, "actor_id"),
    (Table::Events, "actor_id"),
];

static ACTOR_SCOPE: LazyLock<String> = LazyLock::new(|| {
    let referenced: Vec<String> = ACTOR_COLUMNS
        .iter()
        .map(|(table, column)| {
            format!(
                "SELECT {column} FROM {} WHERE {}",
                table.name(),
                table.scope()
            )
        })
        .collect();
    format!("id IN ({})", referenced.join(" UNION "))
});

impl Table {
    /// Ordered so each table's immediate foreign keys point backwards.
    pub(crate) const ALL: [Table; 14] = [
        Table::Actors,
        Table::Projects,
        Table::Goals,
        Table::Epics,
        Table::TaskTypes,
        Table::Tasks,
        Table::EpicDependencies,
        Table::TaskDependencies,
        Table::Documents,
        Table::DocumentRevisions,
        Table::Sessions,
        Table::Submissions,
        Table::Reviews,
        Table::Events,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Table::Projects => "projects",
            Table::Goals => "goals",
            Table::Epics => "epics",
            Table::TaskTypes => "task_types",
            Table::Tasks => "tasks",
            Table::EpicDependencies => "epic_dependencies",
            Table::TaskDependencies => "task_dependencies",
            Table::Documents => "documents",
            Table::DocumentRevisions => "document_revisions",
            Table::Sessions => "sessions",
            Table::Submissions => "submissions",
            Table::Reviews => "reviews",
            Table::Actors => "actors",
            Table::Events => "events",
        }
    }

    /// SQL filter selecting this table's rows of the project bound as `?1`.
    pub(crate) fn scope(self) -> &'static str {
        match self {
            Table::Projects => "id = ?1",
            Table::DocumentRevisions => {
                "document_id IN (SELECT id FROM documents WHERE project_id = ?1)"
            }
            Table::Sessions | Table::Submissions => {
                "task_id IN (SELECT id FROM tasks WHERE project_id = ?1)"
            }
            Table::Reviews => {
                "submission_id IN (SELECT s.id FROM submissions s \
                 JOIN tasks t ON t.id = s.task_id WHERE t.project_id = ?1)"
            }
            Table::Actors => ACTOR_SCOPE.as_str(),
            Table::Goals
            | Table::Epics
            | Table::TaskTypes
            | Table::Tasks
            | Table::EpicDependencies
            | Table::TaskDependencies
            | Table::Documents
            | Table::Events => "project_id = ?1",
        }
    }
}

#[cfg(test)]
mod tests;
