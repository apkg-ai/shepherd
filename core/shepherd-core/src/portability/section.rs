use super::tables::Table;

/// The array members of an ExportDocument, in export.schema.json order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Goals,
    Epics,
    Tasks,
    TaskTypes,
    Dependencies,
    Documents,
    DocumentRevisions,
    Sessions,
    Submissions,
    Reviews,
    Actors,
    Events,
}

impl Section {
    pub const ALL: [Section; 12] = [
        Section::Goals,
        Section::Epics,
        Section::Tasks,
        Section::TaskTypes,
        Section::Dependencies,
        Section::Documents,
        Section::DocumentRevisions,
        Section::Sessions,
        Section::Submissions,
        Section::Reviews,
        Section::Actors,
        Section::Events,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Section::Goals => "goals",
            Section::Epics => "epics",
            Section::Tasks => "tasks",
            Section::TaskTypes => "task_types",
            Section::Dependencies => "dependencies",
            Section::Documents => "documents",
            Section::DocumentRevisions => "document_revisions",
            Section::Sessions => "sessions",
            Section::Submissions => "submissions",
            Section::Reviews => "reviews",
            Section::Actors => "actors",
            Section::Events => "events",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.name() == name)
    }

    pub(crate) fn tables(self) -> &'static [Table] {
        match self {
            Section::Goals => &[Table::Goals],
            Section::Epics => &[Table::Epics],
            Section::Tasks => &[Table::Tasks],
            Section::TaskTypes => &[Table::TaskTypes],
            Section::Dependencies => &[Table::EpicDependencies, Table::TaskDependencies],
            Section::Documents => &[Table::Documents],
            Section::DocumentRevisions => &[Table::DocumentRevisions],
            Section::Sessions => &[Table::Sessions],
            Section::Submissions => &[Table::Submissions],
            Section::Reviews => &[Table::Reviews],
            Section::Actors => &[Table::Actors],
            Section::Events => &[Table::Events],
        }
    }
}
