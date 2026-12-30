import type { Actor } from "../api/generated/model/actor";
import type { BrowserSession } from "../api/generated/model/browserSession";
import type { Claim } from "../api/generated/model/claim";
import type { Counts } from "../api/generated/model/counts";
import type { Dependency } from "../api/generated/model/dependency";
import type { Document } from "../api/generated/model/document";
import type { DocumentRevision } from "../api/generated/model/documentRevision";
import type { Eligibility } from "../api/generated/model/eligibility";
import type { Epic } from "../api/generated/model/epic";
import type { Event } from "../api/generated/model/event";
import type { EntityStatus } from "../api/generated/model/entityStatus";
import type { Goal } from "../api/generated/model/goal";
import type { Graph } from "../api/generated/model/graph";
import type { GraphNodesItem } from "../api/generated/model/graphNodesItem";
import type { Learning } from "../api/generated/model/learning";
import type { Project } from "../api/generated/model/project";
import type { ProjectSettings } from "../api/generated/model/projectSettings";
import type { Task } from "../api/generated/model/task";
import type { TaskPhase } from "../api/generated/model/taskPhase";
import type { TaskType } from "../api/generated/model/taskType";
import type { ReviewPolicy } from "../api/generated/model/reviewPolicy";
import type { Review } from "../api/generated/model/review";
import type { Session } from "../api/generated/model/session";
import type { Submission } from "../api/generated/model/submission";

const now = () => new Date().toISOString();

const emptyCounts: Counts = { total: 0, done: 0, cancelled: 0, waived: 0 };

const defaultSettings: ProjectSettings = {
  proposal_gate: false,
  planning_required: true,
  plan_review: "human",
  work_review: "human",
  memory: true,
};

const defaultEligibility: Eligibility = {
  can_plan: false,
  can_execute: false,
  can_review: false,
  reasons: [],
  allowed_actions: [],
};

export function makeActor(overrides?: Partial<Actor>): Actor {
  return {
    id: crypto.randomUUID(),
    kind: "human",
    label: "Owner",
    revoked: false,
    ...overrides,
  };
}

export function makeBrowserSession(overrides?: Partial<BrowserSession>): BrowserSession {
  return {
    actor: makeActor(),
    csrf_token: "test-csrf-token",
    expires_at: new Date(Date.now() + 3_600_000).toISOString(),
    ...overrides,
  };
}

export function makeProject(overrides?: Partial<Project>): Project {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    name: "Test project",
    description: "",
    settings: defaultSettings,
    archived: false,
    epic_counts: { ...emptyCounts },
    archives: [],
    ...overrides,
  };
}

export function makeGoal(overrides?: Partial<Goal>): Goal {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    project_id: crypto.randomUUID(),
    title: "Test goal",
    description: "",
    archived: false,
    completed: false,
    epic_counts: { ...emptyCounts },
    archives: [],
    ...overrides,
  };
}

export function makeEpic(overrides?: Partial<Epic> & { status?: EntityStatus }): Epic {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    project_id: crypto.randomUUID(),
    goal_id: crypto.randomUUID(),
    title: "Test epic",
    description: "",
    status: "open",
    archived: false,
    blocks: [],
    eligibility: { ...defaultEligibility },
    task_counts: { ...emptyCounts },
    cancellations: [],
    archives: [],
    ...overrides,
  };
}

export function makeTask(
  overrides?: Partial<Task> & { status?: EntityStatus; phase?: TaskPhase },
): Task {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    project_id: crypto.randomUUID(),
    epic_id: crypto.randomUUID(),
    title: "Test task",
    description: "",
    type_key: "code",
    status: "open",
    phase: "planning",
    planning_required: true,
    plan_review: "human" as ReviewPolicy,
    work_review: "human" as ReviewPolicy,
    selected_plan_revision_ids: [],
    accepted_plan_submission_ids: [],
    archived: false,
    blocks: [],
    waivers: [],
    attempt_count: 0,
    eligibility: { ...defaultEligibility },
    cancellations: [],
    archives: [],
    ...overrides,
  };
}

export function makeTaskType(overrides?: Partial<TaskType>): TaskType {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    project_id: crypto.randomUUID(),
    key: "code",
    label: "Code",
    archived: false,
    builtin: true,
    requires_pull_request: false,
    runs_last: false,
    ...overrides,
  };
}

export function makeGraphNode(overrides?: Partial<GraphNodesItem>): GraphNodesItem {
  return {
    id: crypto.randomUUID(),
    title: "Test node",
    status: "open",
    eligibility: {
      can_plan: true,
      can_execute: false,
      can_review: false,
      reasons: [],
      allowed_actions: [],
    },
    counts: { total: 0, done: 0, cancelled: 0, waived: 0 },
    ...overrides,
  };
}

export function makeDependency(overrides?: Partial<Dependency>): Dependency {
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: "2026-10-01T00:00:00Z",
    updated_at: "2026-10-01T00:00:00Z",
    project_id: crypto.randomUUID(),
    level: "epic",
    dependent_id: crypto.randomUUID(),
    prerequisite_id: crypto.randomUUID(),
    ...overrides,
  };
}

export function makeGraph(overrides?: Partial<Graph>): Graph {
  return {
    level: "epic",
    scope_id: crypto.randomUUID(),
    nodes: [],
    dependencies: [],
    ...overrides,
  };
}

export function makePage<T>(items: T[], nextCursor?: string) {
  return {
    items,
    ...(nextCursor !== undefined && { next_cursor: nextCursor }),
  };
}

export function makeDocument(overrides?: Partial<Document>): Document {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    project_id: crypto.randomUUID(),
    owner_kind: "task",
    owner_id: crypto.randomUUID(),
    kind: "note",
    title: "Test document",
    latest_revision_id: crypto.randomUUID(),
    ...overrides,
  };
}

export function makeDocumentRevision(overrides?: Partial<DocumentRevision>): DocumentRevision {
  return {
    id: crypto.randomUUID(),
    document_id: crypto.randomUUID(),
    number: 1,
    body: "",
    links: [],
    actor_id: crypto.randomUUID(),
    created_at: now(),
    ...overrides,
  };
}

export function makeSubmission(overrides?: Partial<Submission>): Submission {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    revision: 1,
    created_at: ts,
    updated_at: ts,
    task_id: crypto.randomUUID(),
    kind: "plan",
    producer_id: crypto.randomUUID(),
    document_revision_ids: [],
    session_id: crypto.randomUUID(),
    policy: "human",
    status: "pending",
    created_context_revision: 1,
    ...overrides,
  };
}

export function makeSession(overrides?: Partial<Session>): Session {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    task_id: crypto.randomUUID(),
    claim_id: crypto.randomUUID(),
    actor_id: crypto.randomUUID(),
    phase: "plan",
    started_at: ts,
    ended_at: ts,
    outcome: "succeeded",
    summary: "",
    failure_reason: "",
    pull_request_url: "",
    client: "",
    client_session_id: "",
    learnings: "",
    document_revision_ids: [],
    links: [],
    ...overrides,
  };
}

export function makeLearning(overrides?: Partial<Learning>): Learning {
  return {
    session_id: crypto.randomUUID(),
    task_id: crypto.randomUUID(),
    actor_id: crypto.randomUUID(),
    recorded_at: now(),
    body: "",
    ...overrides,
  };
}

export function makeClaim(overrides?: Partial<Claim>): Claim {
  const ts = now();
  return {
    id: crypto.randomUUID(),
    task_id: crypto.randomUUID(),
    actor_id: crypto.randomUUID(),
    phase: "execute",
    submission_ids: [],
    acquired_at: ts,
    expires_at: new Date(Date.now() + 3_600_000).toISOString(),
    status: "active",
    task_revision: 1,
    plan_revision_ids: [],
    ...overrides,
  };
}

export function makeReview(overrides?: Partial<Review>): Review {
  return {
    id: crypto.randomUUID(),
    submission_id: crypto.randomUUID(),
    actor_id: crypto.randomUUID(),
    decision: "approve",
    reason: "",
    created_at: now(),
    ...overrides,
  };
}

let eventSeq = 0;

/** A committed change; ids must be UUIDs for the feed to accept it. */
export function makeEvent(overrides: Partial<Event> & Pick<Event, "type" | "project_id">): Event {
  return {
    id: String(++eventSeq),
    actor_id: crypto.randomUUID(),
    command_id: crypto.randomUUID(),
    resource_id: crypto.randomUUID(),
    resource_revision: 1,
    occurred_at: now(),
    affected_ids: [],
    action: "update",
    reason: "",
    ...overrides,
  };
}
