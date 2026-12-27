export const HISTORY_KINDS = [
  "all",
  "work",
  "reviews",
  "planning",
  "documents",
  "settings",
] as const;
export type HistoryKind = (typeof HISTORY_KINDS)[number];

export const HISTORY_BYS = ["anyone", "you", "agents", "system"] as const;
export type HistoryBy = (typeof HISTORY_BYS)[number];

export const KIND_LABEL_KEYS: Record<HistoryKind, string> = {
  all: "history.filter.kindAll",
  work: "history.filter.kindWork",
  reviews: "history.filter.kindReviews",
  planning: "history.filter.kindPlanning",
  documents: "history.filter.kindDocuments",
  settings: "history.filter.kindSettings",
};

export const BY_LABEL_KEYS: Record<HistoryBy, string> = {
  anyone: "history.filter.byAnyone",
  you: "history.filter.byYou",
  agents: "history.filter.byAgents",
  system: "history.filter.bySystem",
};

/** The event types each Show option keeps; undefined keeps every type. */
export const KIND_TYPES: Record<HistoryKind, readonly string[] | undefined> = {
  all: undefined,
  work: ["task.changed", "claim.changed", "session.recorded"],
  reviews: ["submission.changed", "review.recorded"],
  planning: ["goal.changed", "epic.changed", "dependency.changed"],
  documents: ["document.changed"],
  settings: ["project.changed", "task_type.changed"],
};
