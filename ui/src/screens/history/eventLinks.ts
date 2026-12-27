import type { Event } from "../../api/generated/model/event";
import { documentPath } from "../documents/owner";
import { submissionPath } from "../review/paths";

export type EventTargetKind =
  | "project"
  | "goal"
  | "epic"
  | "task"
  | "document"
  | "submission"
  | "settings";

export interface EventTarget {
  kind: EventTargetKind;
  path: string;
}

/**
 * Where an event's subject can be opened. Events carry ids only (plan/08 affected_ids order);
 * a dependency names no level, so it has no single page.
 */
export function eventTarget(projectId: string, event: Event): EventTarget | null {
  const base = `/projects/${projectId}`;
  const [first] = event.affected_ids;
  switch (event.type) {
    case "project.changed":
      return { kind: "project", path: base };
    case "goal.changed":
      return { kind: "goal", path: `${base}/goals/${event.resource_id}` };
    case "epic.changed":
      return { kind: "epic", path: `${base}/epics/${event.resource_id}` };
    case "task.changed":
      return { kind: "task", path: `${base}/tasks/${event.resource_id}` };
    case "claim.changed":
    case "session.recorded":
      return first ? { kind: "task", path: `${base}/tasks/${first}` } : null;
    case "document.changed":
      return { kind: "document", path: documentPath(projectId, event.resource_id) };
    case "submission.changed":
      return { kind: "submission", path: submissionPath(projectId, event.resource_id) };
    case "review.recorded":
      return first ? { kind: "submission", path: submissionPath(projectId, first) } : null;
    case "task_type.changed":
      return { kind: "settings", path: `${base}/settings` };
    case "dependency.changed":
      return null;
  }
}

/** Where the subject links; a submission's or review's subject is its task. */
export function subjectTarget(projectId: string, event: Event): string | null {
  const base = `/projects/${projectId}`;
  const [first, second] = event.affected_ids;
  switch (event.type) {
    case "submission.changed":
      return first ? `${base}/tasks/${first}` : null;
    case "review.recorded":
      return second ? `${base}/tasks/${second}` : null;
    case "dependency.changed":
      return null;
    default:
      return eventTarget(projectId, event)?.path ?? null;
  }
}
