//! The tools: every non-null `mcp` entry of plan/contracts/adapter-map.json, in its order.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Projects(ProjectTool),
    Epics(EpicTool),
    Tasks(TaskTool),
    Dependencies(DependencyTool),
    Claims(ClaimTool),
    Documents(DocumentTool),
    Reviews(ReviewTool),
    History(HistoryTool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectTool {
    ListProjects,
    GetProject,
    ListGoals,
    GetGoal,
    GetGoalGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpicTool {
    ListEpics,
    CreateEpic,
    GetEpic,
    UpdateEpic,
    BlockEpic,
    GetEpicGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskTool {
    ListTasks,
    CreateTask,
    GetTask,
    UpdateTask,
    BlockTask,
    ListTaskTypes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyTool {
    ListDependencies,
    CreateDependency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimTool {
    ListWork,
    GetTaskContext,
    ClaimTask,
    ListClaims,
    RenewClaim,
    ReleaseClaim,
    ReportClaim,
    ListTaskSessions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentTool {
    ListDocuments,
    CreateDocument,
    GetDocument,
    ListDocumentRevisions,
    CreateDocumentRevision,
    GetDocumentRevision,
    SelectTaskPlan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewTool {
    ListSubmissions,
    GetSubmission,
    WithdrawSubmission,
    ReviewSubmission,
    ListSubmissionReviews,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryTool {
    ListHistory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Read,
    Write,
    /// Only the owner can undo it.
    Destructive,
}

#[derive(Debug)]
pub struct Entry {
    pub op: Op,
    pub operation_id: &'static str,
    pub effect: Effect,
    /// A retry with the same idempotency key returns the stored result instead of running again.
    pub replays: bool,
    pub description: &'static str,
}

const fn read(op: Op, operation_id: &'static str, description: &'static str) -> Entry {
    Entry {
        op,
        operation_id,
        effect: Effect::Read,
        replays: true,
        description,
    }
}

const fn write(op: Op, operation_id: &'static str, description: &'static str) -> Entry {
    Entry {
        op,
        operation_id,
        effect: Effect::Write,
        replays: true,
        description,
    }
}

/// Hierarchy-family commands re-run on a same-key retry until #99 lands; then make them `write`.
const fn unreplayed(op: Op, operation_id: &'static str, description: &'static str) -> Entry {
    Entry {
        op,
        operation_id,
        effect: Effect::Write,
        replays: false,
        description,
    }
}

const fn destructive(op: Op, operation_id: &'static str, description: &'static str) -> Entry {
    Entry {
        op,
        operation_id,
        effect: Effect::Destructive,
        replays: true,
        description,
    }
}

const fn unreplayed_destructive(
    op: Op,
    operation_id: &'static str,
    description: &'static str,
) -> Entry {
    Entry {
        effect: Effect::Destructive,
        ..unreplayed(op, operation_id, description)
    }
}

pub const TOOLS: [Entry; 40] = [
    read(
        Op::Projects(ProjectTool::ListProjects),
        "listProjects",
        "List projects.",
    ),
    read(
        Op::Projects(ProjectTool::GetProject),
        "getProject",
        "Show a project with its settings and revision.",
    ),
    read(
        Op::Projects(ProjectTool::ListGoals),
        "listGoals",
        "List a project's goals.",
    ),
    read(
        Op::Projects(ProjectTool::GetGoal),
        "getGoal",
        "Show a goal.",
    ),
    read(
        Op::Projects(ProjectTool::GetGoalGraph),
        "getGoalGraph",
        "Show a goal's epic dependency graph.",
    ),
    read(
        Op::Epics(EpicTool::ListEpics),
        "listEpics",
        "List a project's epics, optionally for one goal or status.",
    ),
    unreplayed(
        Op::Epics(EpicTool::CreateEpic),
        "createEpic",
        "Create an epic in a goal, within the project's proposal policy.",
    ),
    read(
        Op::Epics(EpicTool::GetEpic),
        "getEpic",
        "Show an epic with its revision.",
    ),
    unreplayed(
        Op::Epics(EpicTool::UpdateEpic),
        "updateEpic",
        "Edit an epic's title or description; expected_revision is the revision you read.",
    ),
    unreplayed_destructive(
        Op::Epics(EpicTool::BlockEpic),
        "blockEpic",
        "Block an epic with a reason; every claim beneath it is revoked. Only the owner can unblock it.",
    ),
    read(
        Op::Epics(EpicTool::GetEpicGraph),
        "getEpicGraph",
        "Show an epic's task dependency graph.",
    ),
    read(
        Op::Tasks(TaskTool::ListTasks),
        "listTasks",
        "List a project's tasks, optionally by epic, status, phase or type.",
    ),
    unreplayed(
        Op::Tasks(TaskTool::CreateTask),
        "createTask",
        "Create a task in an epic, within the project's proposal policy.",
    ),
    read(
        Op::Tasks(TaskTool::GetTask),
        "getTask",
        "Show a task with its revision, phase and eligibility reasons.",
    ),
    unreplayed(
        Op::Tasks(TaskTool::UpdateTask),
        "updateTask",
        "Edit a task's text, type or policies; expected_revision is the revision you read.",
    ),
    unreplayed_destructive(
        Op::Tasks(TaskTool::BlockTask),
        "blockTask",
        "Block a task with a reason; active claims are revoked. Only the owner can unblock it.",
    ),
    read(
        Op::Tasks(TaskTool::ListTaskTypes),
        "listTaskTypes",
        "List a project's task types, the values a task's type_key can take.",
    ),
    read(
        Op::Dependencies(DependencyTool::ListDependencies),
        "listDependencies",
        "List dependency edges, optionally within one goal or epic.",
    ),
    unreplayed(
        Op::Dependencies(DependencyTool::CreateDependency),
        "createDependency",
        "Add a dependency edge: the dependent waits for the prerequisite. Cycles are rejected.",
    ),
    read(
        Op::Claims(ClaimTool::ListWork),
        "listWork",
        "List tasks you may claim now in one phase (plan, execute or review). An empty list means nothing is eligible, not that gates may be bypassed.",
    ),
    read(
        Op::Claims(ClaimTool::GetTaskContext),
        "getTaskContext",
        "Show what a worker needs: task, plan, documents and history pointers.",
    ),
    write(
        Op::Claims(ClaimTool::ClaimTask),
        "claimTask",
        "Claim a task for one phase; expected_revision is the task revision you read. This server keeps the lease: name the claim by its id as claim_id to renew, release, report or review, and renew every ttl_seconds/3 while working.",
    ),
    read(
        Op::Claims(ClaimTool::ListClaims),
        "listClaims",
        "List a project's claims, optionally only active ones or one task's.",
    ),
    write(
        Op::Claims(ClaimTool::RenewClaim),
        "renewClaim",
        "Extend a claim this server holds before it expires.",
    ),
    write(
        Op::Claims(ClaimTool::ReleaseClaim),
        "releaseClaim",
        "Give a claim back without reporting.",
    ),
    write(
        Op::Claims(ClaimTool::ReportClaim),
        "reportClaim",
        "Report a claim's outcome with a summary and the document revisions and links that prove it; this ends the claim.",
    ),
    read(
        Op::Claims(ClaimTool::ListTaskSessions),
        "listTaskSessions",
        "List a task's work sessions.",
    ),
    read(
        Op::Documents(DocumentTool::ListDocuments),
        "listDocuments",
        "List documents, optionally for one owner or kind.",
    ),
    write(
        Op::Documents(DocumentTool::CreateDocument),
        "createDocument",
        "Create a document with its first revision.",
    ),
    read(
        Op::Documents(DocumentTool::GetDocument),
        "getDocument",
        "Show a document.",
    ),
    read(
        Op::Documents(DocumentTool::ListDocumentRevisions),
        "listDocumentRevisions",
        "List a document's revisions.",
    ),
    write(
        Op::Documents(DocumentTool::CreateDocumentRevision),
        "createDocumentRevision",
        "Append a revision to a document; expected_revision is the document revision you read. Reviewed revisions stay immutable.",
    ),
    read(
        Op::Documents(DocumentTool::GetDocumentRevision),
        "getDocumentRevision",
        "Show one document revision.",
    ),
    unreplayed(
        Op::Documents(DocumentTool::SelectTaskPlan),
        "selectTaskPlan",
        "Select a plan document revision for a task; expected_revision is the task revision you read.",
    ),
    read(
        Op::Reviews(ReviewTool::ListSubmissions),
        "listSubmissions",
        "List submissions awaiting or past review.",
    ),
    read(
        Op::Reviews(ReviewTool::GetSubmission),
        "getSubmission",
        "Show a submission.",
    ),
    destructive(
        Op::Reviews(ReviewTool::WithdrawSubmission),
        "withdrawSubmission",
        "Withdraw your own pending submission; this cannot be undone.",
    ),
    write(
        Op::Reviews(ReviewTool::ReviewSubmission),
        "reviewSubmission",
        "Approve or reject a submission under agent review. Claim its task in the review phase first and pass that claim's id as claim_id; your own work cannot be reviewed by you.",
    ),
    read(
        Op::Reviews(ReviewTool::ListSubmissionReviews),
        "listSubmissionReviews",
        "List the reviews of a submission.",
    ),
    read(
        Op::History(HistoryTool::ListHistory),
        "listHistory",
        "List a project's audit events, newest first, optionally for one resource.",
    ),
];
