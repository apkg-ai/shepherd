use super::staging::PROJECT;
use crate::portability::section::Section;
use crate::portability::tables::{ACTOR_COLUMNS, Table};

/// What an id column must name among the staged records.
#[derive(Clone, Copy, Debug)]
pub(super) enum Target {
    Project,
    Section(Section),
    /// Documents name a project, epic or task by `owner_kind`.
    DocumentOwner,
}

/// A column holding the id of another imported record.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reference {
    pub(super) table: Table,
    pub(super) column: &'static str,
    pub(super) target: Target,
    /// The column is a JSON array of ids.
    pub(super) array: bool,
}

const fn link(table: Table, column: &'static str, target: Target) -> Reference {
    Reference {
        table,
        column,
        target,
        array: false,
    }
}

const fn of(section: Section) -> Target {
    Target::Section(section)
}

const LINKS: &[Reference] = &[
    link(Table::Goals, "project_id", Target::Project),
    link(Table::Epics, "project_id", Target::Project),
    link(Table::Epics, "goal_id", of(Section::Goals)),
    link(Table::TaskTypes, "project_id", Target::Project),
    link(Table::Tasks, "project_id", Target::Project),
    link(Table::Tasks, "epic_id", of(Section::Epics)),
    link(
        Table::Tasks,
        "selected_plan_revision_id",
        of(Section::DocumentRevisions),
    ),
    link(
        Table::Tasks,
        "accepted_plan_submission_id",
        of(Section::Submissions),
    ),
    link(Table::EpicDependencies, "project_id", Target::Project),
    link(Table::EpicDependencies, "dependent_id", of(Section::Epics)),
    link(
        Table::EpicDependencies,
        "prerequisite_id",
        of(Section::Epics),
    ),
    link(Table::TaskDependencies, "project_id", Target::Project),
    link(Table::TaskDependencies, "dependent_id", of(Section::Tasks)),
    link(
        Table::TaskDependencies,
        "prerequisite_id",
        of(Section::Tasks),
    ),
    link(Table::Documents, "project_id", Target::Project),
    link(Table::Documents, "owner_id", Target::DocumentOwner),
    link(
        Table::Documents,
        "latest_revision_id",
        of(Section::DocumentRevisions),
    ),
    link(
        Table::DocumentRevisions,
        "document_id",
        of(Section::Documents),
    ),
    link(Table::Sessions, "task_id", of(Section::Tasks)),
    Reference {
        array: true,
        ..link(
            Table::Sessions,
            "document_revision_ids",
            of(Section::DocumentRevisions),
        )
    },
    link(Table::Submissions, "task_id", of(Section::Tasks)),
    link(Table::Submissions, "session_id", of(Section::Sessions)),
    Reference {
        array: true,
        ..link(
            Table::Submissions,
            "document_revision_ids",
            of(Section::DocumentRevisions),
        )
    },
    link(Table::Reviews, "submission_id", of(Section::Submissions)),
    link(Table::Events, "project_id", Target::Project),
];

/// Every reference: the structural links, then each actor column.
pub(super) fn references() -> impl Iterator<Item = Reference> {
    LINKS.iter().copied().chain(
        ACTOR_COLUMNS
            .iter()
            .map(|&(table, column)| link(table, column, of(Section::Actors))),
    )
}

/// Every id column the remap rewrites; sessions keep historical claim ids.
pub(super) fn id_columns() -> impl Iterator<Item = (Table, &'static str, bool)> {
    Table::ALL
        .into_iter()
        // events.id is an integer rowid, not a UUID: the destination renumbers it.
        .filter(|table| *table != Table::Events)
        .map(|table| (table, "id", false))
        .chain(std::iter::once((Table::Sessions, "claim_id", false)))
        .chain(references().map(|reference| (reference.table, reference.column, reference.array)))
        // Event UUIDs no record carries are remapped but not reference-checked.
        .chain([
            (Table::Events, "resource_id", false),
            (Table::Events, "command_id", false),
            (Table::Events, "affected_ids", true),
        ])
}

impl Target {
    /// SQL for the id_map kind the value must have, over a row aliased `t`.
    pub(super) fn kind_sql(self) -> String {
        match self {
            Target::Project => format!("'{PROJECT}'"),
            Target::Section(section) => format!("'{}'", section.name()),
            Target::DocumentOwner => format!(
                "CASE t.owner_kind WHEN 'project' THEN '{PROJECT}' WHEN 'epic' THEN '{}' ELSE '{}' END",
                Section::Epics.name(),
                Section::Tasks.name()
            ),
        }
    }

    pub(super) fn message(self) -> String {
        match self {
            Target::Project => "must be the exported project's id".into(),
            Target::Section(section) => format!("must name a record in {}", section.name()),
            Target::DocumentOwner => "must name a record of the document's owner_kind".into(),
        }
    }
}

/// The ExportDocument member path of a stored column.
pub(super) fn wire_field(column: &str) -> String {
    match column {
        "archive_actor_id" | "block_actor_id" | "waiver_actor_id" | "cancellation_actor_id" => {
            format!("{}s/0/actor_id", column.trim_end_matches("_actor_id"))
        }
        "selected_plan_revision_id" | "accepted_plan_submission_id" => format!("{column}s/0"),
        _ => column.to_string(),
    }
}
