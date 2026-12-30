import { QueryClient, type QueryKey } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import { makeEvent, makeGraph, makeGraphNode } from "../test/fixtures";
import type { Event } from "./generated/model/event";
import { getListClaimsQueryKey } from "./generated/claims/claims";
import { getListDependenciesQueryKey } from "./generated/dependencies/dependencies";
import {
  getGetDocumentQueryKey,
  getGetDocumentRevisionQueryKey,
  getListDocumentRevisionsInfiniteQueryKey,
  getListDocumentsQueryKey,
} from "./generated/documents/documents";
import {
  getGetEpicGraphQueryKey,
  getGetEpicQueryKey,
  getListEpicsQueryKey,
} from "./generated/epics/epics";
import {
  getGetGoalGraphQueryKey,
  getGetGoalQueryKey,
  getListGoalsQueryKey,
} from "./generated/goals/goals";
import { getListHistoryInfiniteQueryKey } from "./generated/history/history";
import { getListAgentsQueryKey } from "./generated/identity/identity";
import { getGetProjectQueryKey, getListProjectsQueryKey } from "./generated/projects/projects";
import {
  getGetSubmissionQueryKey,
  getListSubmissionReviewsQueryKey,
  getListSubmissionsInfiniteQueryKey,
} from "./generated/reviews/reviews";
import {
  getListEpicLearningsInfiniteQueryKey,
  getListTaskSessionsQueryKey,
} from "./generated/sessions/sessions";
import { getListTaskTypesQueryKey } from "./generated/task-types/task-types";
import { getGetTaskQueryKey, getListTasksQueryKey } from "./generated/tasks/tasks";
import { getGetTaskContextQueryKey, getListWorkQueryKey } from "./generated/work/work";
import { invalidateForEvents, resyncProject } from "./invalidate";

const id = () => crypto.randomUUID();
const P = id();
const OTHER = id();
const goal = id();
const otherGoal = id();
const epic = id();
const otherEpic = id();
const task = id();
const sibling = id();
const otherEpicTask = id();
const submission = id();
const document = id();
const revision = id();

const graphOf = (...nodes: string[]) =>
  makeGraph({ nodes: nodes.map((node) => makeGraphNode({ id: node })) });

/** Every query a screen of project P can hold, plus neighbours that must stay untouched. */
const CACHE: Record<string, { key: QueryKey; data?: unknown }> = {
  project: { key: getGetProjectQueryKey(P) },
  goals: { key: getListGoalsQueryKey(P, { limit: 200 }) },
  goal: { key: getGetGoalQueryKey(P, goal) },
  goalGraph: { key: getGetGoalGraphQueryKey(P, goal), data: graphOf(epic) },
  otherGoalGraph: { key: getGetGoalGraphQueryKey(P, otherGoal), data: graphOf(otherEpic) },
  epics: { key: getListEpicsQueryKey(P, { goal_id: goal }) },
  epic: { key: getGetEpicQueryKey(P, epic) },
  epicGraph: { key: getGetEpicGraphQueryKey(P, epic), data: graphOf(task, sibling) },
  otherEpicGraph: { key: getGetEpicGraphQueryKey(P, otherEpic), data: graphOf(otherEpicTask) },
  epicLearnings: { key: getListEpicLearningsInfiniteQueryKey(P, epic) },
  otherEpicLearnings: { key: getListEpicLearningsInfiniteQueryKey(P, otherEpic) },
  tasks: { key: getListTasksQueryKey(P, { epic_id: epic }) },
  task: { key: getGetTaskQueryKey(P, task) },
  sibling: { key: getGetTaskQueryKey(P, sibling) },
  context: { key: getGetTaskContextQueryKey(P, task) },
  sessions: { key: getListTaskSessionsQueryKey(P, task) },
  work: { key: getListWorkQueryKey(P) },
  claims: { key: getListClaimsQueryKey(P) },
  taskClaims: { key: getListClaimsQueryKey(P, { task_id: task, active: true }) },
  dependencies: { key: getListDependenciesQueryKey(P, { scope_id: epic }) },
  submissions: { key: getListSubmissionsInfiniteQueryKey(P, { status: "pending" }) },
  submission: { key: getGetSubmissionQueryKey(P, submission) },
  reviews: { key: getListSubmissionReviewsQueryKey(P, submission) },
  documents: { key: getListDocumentsQueryKey(P, { owner_id: task }) },
  document: { key: getGetDocumentQueryKey(P, document) },
  revisions: { key: getListDocumentRevisionsInfiniteQueryKey(P, document) },
  revision: { key: getGetDocumentRevisionQueryKey(P, revision) },
  history: { key: getListHistoryInfiniteQueryKey(P) },
  taskHistory: { key: getListHistoryInfiniteQueryKey(P, { resource_id: task }) },
  taskTypes: { key: getListTaskTypesQueryKey(P) },
  registry: { key: getListProjectsQueryKey() },
  agents: { key: getListAgentsQueryKey() },
  otherProject: { key: getGetProjectQueryKey(OTHER) },
  otherProjectGraph: { key: getGetEpicGraphQueryKey(OTHER, epic), data: graphOf(task) },
};

function seeded() {
  const queryClient = new QueryClient();
  for (const { key, data } of Object.values(CACHE)) queryClient.setQueryData(key, data ?? {});
  return queryClient;
}

function invalidatedIn(queryClient: QueryClient) {
  return Object.entries(CACHE)
    .filter(([, { key }]) => queryClient.getQueryState(key)?.isInvalidated)
    .map(([name]) => name)
    .sort();
}

async function invalidatedBy(...events: Event[]) {
  const queryClient = seeded();
  await invalidateForEvents(queryClient, P, events);
  return invalidatedIn(queryClient);
}

const event = (overrides: Partial<Event> & Pick<Event, "type">) =>
  makeEvent({ project_id: P, ...overrides });

describe("invalidateForEvents", () => {
  it("refreshes the project page and the registry on a project change", async () => {
    expect(await invalidatedBy(event({ type: "project.changed", resource_id: P }))).toEqual(
      ["history", "project", "registry"].sort(),
    );
  });

  it("refreshes the goal and its list on a goal change", async () => {
    expect(await invalidatedBy(event({ type: "goal.changed", resource_id: goal }))).toEqual(
      ["goal", "goals", "history", "project"].sort(),
    );
  });

  it("epic status change refreshes the active goal graph and dependent eligibility", async () => {
    const changed = event({ type: "epic.changed", resource_id: epic, affected_ids: [goal] });
    expect(await invalidatedBy(changed)).toEqual(
      [
        "context",
        "epic",
        "epicGraph",
        "epics",
        "goal",
        "goalGraph",
        "goals",
        "history",
        "otherEpicGraph",
        "project",
        "registry",
        "sibling",
        "task",
        "tasks",
        "work",
      ].sort(),
    );
  });

  it("task status change refreshes the active epic graph and the goal graph counts", async () => {
    const changed = event({ type: "task.changed", resource_id: task, affected_ids: [epic] });
    expect(await invalidatedBy(changed)).toEqual(
      [
        "context",
        "epic",
        "epicGraph",
        "epicLearnings",
        "epics",
        "goalGraph",
        "history",
        "sibling",
        "submissions",
        "task",
        "taskHistory",
        "tasks",
        "work",
      ].sort(),
    );
  });

  it("a task change refreshes its epic's learnings and leaves another epic's alone", async () => {
    const changed = event({ type: "task.changed", resource_id: task, affected_ids: [epic] });
    const invalidated = await invalidatedBy(changed);
    expect(invalidated).toContain("epicLearnings");
    expect(invalidated).not.toContain("otherEpicLearnings");
  });

  it("task dependency change refreshes the active epic graph and eligibility", async () => {
    const changed = event({
      type: "dependency.changed",
      affected_ids: [task, sibling, epic],
    });
    expect(await invalidatedBy(changed)).toEqual(
      [
        "context",
        "dependencies",
        "epicGraph",
        "history",
        "sibling",
        "task",
        "tasks",
        "work",
      ].sort(),
    );
  });

  it("epic dependency change refreshes the goal graph and the dependent epic", async () => {
    const changed = event({
      type: "dependency.changed",
      affected_ids: [epic, otherEpic, goal],
    });
    expect(await invalidatedBy(changed)).toEqual(
      [
        "context",
        "dependencies",
        "epic",
        "epicGraph",
        "goalGraph",
        "history",
        "sibling",
        "task",
        "tasks",
        "work",
      ].sort(),
    );
  });

  it("claim-only change refreshes the graph drawing the task without its list or epic", async () => {
    const changed = event({ type: "claim.changed", action: "acquireClaim", affected_ids: [task] });
    expect(await invalidatedBy(changed)).toEqual(
      [
        "claims",
        "context",
        "epicGraph",
        "history",
        "submissions",
        "task",
        "taskClaims",
        "work",
      ].sort(),
    );
  });

  it("a lease renewal touches only claims and the task context", async () => {
    const renewed = event({ type: "claim.changed", action: "renewClaim", affected_ids: [task] });
    expect(await invalidatedBy(renewed)).toEqual(["claims", "context", "history", "taskClaims"]);
  });

  it("a recorded session refreshes the task and its sessions", async () => {
    const recorded = event({ type: "session.recorded", affected_ids: [task] });
    expect(await invalidatedBy(recorded)).toEqual(["context", "history", "sessions", "task"]);
  });

  it("a document change keeps immutable revisions cached", async () => {
    const changed = event({
      type: "document.changed",
      resource_id: document,
      affected_ids: [task],
    });
    expect(await invalidatedBy(changed)).toEqual(
      ["context", "document", "documents", "history", "revisions"].sort(),
    );
  });

  it("a submission change refreshes queues and its task", async () => {
    const changed = event({
      type: "submission.changed",
      resource_id: submission,
      affected_ids: [task],
    });
    expect(await invalidatedBy(changed)).toEqual(
      ["context", "history", "submission", "submissions", "task"].sort(),
    );
  });

  it("a recorded review refreshes its submission, reviews and task", async () => {
    const recorded = event({ type: "review.recorded", affected_ids: [submission, task] });
    expect(await invalidatedBy(recorded)).toEqual(
      ["context", "history", "reviews", "submission", "submissions", "task"].sort(),
    );
  });

  it("a task type change refreshes the type registry", async () => {
    expect(await invalidatedBy(event({ type: "task_type.changed" }))).toEqual([
      "history",
      "taskTypes",
    ]);
  });

  it("applies a batch in one pass", async () => {
    const batch = [
      event({ type: "task_type.changed" }),
      event({ type: "session.recorded", affected_ids: [task] }),
    ];
    expect(await invalidatedBy(...batch)).toEqual(
      ["context", "history", "sessions", "task", "taskTypes"].sort(),
    );
  });
});

describe("resyncProject", () => {
  it("refreshes every query of the project and the registry, nothing else", async () => {
    const queryClient = seeded();
    await resyncProject(queryClient, P);
    const untouched = ["agents", "otherProject", "otherProjectGraph"];
    expect(invalidatedIn(queryClient)).toEqual(
      Object.keys(CACHE)
        .filter((name) => !untouched.includes(name))
        .sort(),
    );
    expect(queryClient.getQueryData(CACHE.task!.key)).toEqual({});
  });
});
