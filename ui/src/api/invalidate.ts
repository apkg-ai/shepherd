import type { Query, QueryClient } from "@tanstack/react-query";
import type { Event } from "./generated/model/event";
import type { EventType } from "./generated/model/eventType";
import type { Graph } from "./generated/model/graph";
import { isRegistryKey, keyPath, type KeyPath } from "./queryKeys";

type Target = (path: KeyPath, query: Query) => boolean;

const ANY = "*";

/** A path below the project; `*` matches one segment and any params match. */
function at(...pattern: string[]): Target {
  return ({ segments }) =>
    segments.length === pattern.length &&
    pattern.every((part, i) => part === ANY || part === segments[i]);
}

const goalGraph = at("goals", ANY, "graph");
const epicGraph = at("epics", ANY, "graph");

/** The goal or epic graph that draws a node: its style and counts follow the node. */
function graphContaining(nodeId: string): Target {
  return (path, query) =>
    (goalGraph(path, query) || epicGraph(path, query)) &&
    ((query.state.data as Graph | undefined)?.nodes.some((node) => node.id === nodeId) ?? false);
}

/** Project history, unfiltered or filtered to this event's resource. */
function history(event: Event): Target {
  return (path) =>
    path.segments.length === 1 &&
    path.segments[0] === "history" &&
    (path.params["resource_id"] === undefined || path.params["resource_id"] === event.resource_id);
}

// plan/08 "Event consumers"; affected_ids carry the owning or related ids per type.
const RULES: Record<EventType, (event: Event) => Target[]> = {
  "project.changed": () => [at()],
  "goal.changed": (e) => [at(), at("goals"), at("goals", e.resource_id)],
  "epic.changed": (e) => {
    const [goal] = e.affected_ids;
    return [
      at(),
      at("goals"),
      at("goals", goal),
      at("goals", goal, "graph"),
      at("epics"),
      at("epics", ANY),
      // Eligibility of tasks in this epic and in the epics that depend on it.
      epicGraph,
      at("tasks"),
      at("tasks", ANY),
      at("tasks", ANY, "context"),
      at("work"),
    ];
  },
  "task.changed": (e) => {
    const [epic] = e.affected_ids;
    return [
      at("tasks"),
      // Sibling tasks that depend on this one change eligibility too.
      at("tasks", ANY),
      at("tasks", ANY, "context"),
      at("epics"),
      at("epics", epic),
      at("epics", epic, "graph"),
      // An accepted work submission adds its learnings to the epic's list.
      at("epics", epic, "learnings"),
      graphContaining(epic),
      at("work"),
      at("submissions"),
    ];
  },
  "dependency.changed": (e) => {
    const [dependent, , scope] = e.affected_ids;
    return [
      at("dependencies"),
      at("goals", scope, "graph"),
      at("epics", scope, "graph"),
      // An epic dependency changes the eligibility of every task in the dependent epic.
      at("epics", dependent),
      at("epics", dependent, "graph"),
      at("tasks"),
      at("tasks", ANY),
      at("tasks", ANY, "context"),
      at("work"),
    ];
  },
  "claim.changed": (e) => {
    const [task] = e.affected_ids;
    // A renewal only moves the lease expiry, which no view draws.
    if (e.action === "renewClaim") return [at("claims"), at("tasks", task, "context")];
    return [
      at("claims"),
      at("tasks", task),
      at("tasks", task, "context"),
      graphContaining(task),
      at("work"),
      at("submissions"),
    ];
  },
  "session.recorded": (e) => {
    const [task] = e.affected_ids;
    return [at("tasks", task), at("tasks", task, "context"), at("tasks", task, "sessions")];
  },
  "document.changed": (e) => [
    at("documents"),
    at("documents", e.resource_id),
    at("documents", e.resource_id, "revisions"),
    at("tasks", ANY, "context"),
  ],
  "submission.changed": (e) => {
    const [task] = e.affected_ids;
    return [
      at("submissions"),
      at("submissions", e.resource_id),
      at("tasks", task),
      at("tasks", task, "context"),
    ];
  },
  "review.recorded": (e) => {
    const [submission, task] = e.affected_ids;
    return [
      at("submissions"),
      at("submissions", submission),
      at("submissions", submission, "reviews"),
      at("tasks", task),
      at("tasks", task, "context"),
    ];
  },
  "task_type.changed": () => [at("task-types")],
};

// Registry cards show each project's name and epic counts.
const REGISTRY_EVENTS: ReadonlySet<EventType> = new Set(["project.changed", "epic.changed"]);

/** One cache pass for a batch of events: only mounted queries refetch, the rest turn stale. */
export function invalidateForEvents(
  queryClient: QueryClient,
  projectId: string,
  events: readonly Event[],
) {
  const targets = events.flatMap((event) => [...RULES[event.type](event), history(event)]);
  const registry = events.some((event) => REGISTRY_EVENTS.has(event.type));
  return queryClient.invalidateQueries({
    predicate: (query) => {
      if (registry && isRegistryKey(query.queryKey)) return true;
      const path = keyPath(query.queryKey, projectId);
      return path !== null && targets.some((target) => target(path, query));
    },
  });
}

/** Everything the project's feed may have missed; invalidation keeps unsaved drafts in place. */
export function resyncProject(queryClient: QueryClient, projectId: string) {
  return queryClient.invalidateQueries({
    predicate: (query) =>
      isRegistryKey(query.queryKey) || keyPath(query.queryKey, projectId) !== null,
  });
}
