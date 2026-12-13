import { describe, expect, it } from "vitest";
import type { EventType } from "../../api/generated/model/eventType";
import { makeEvent } from "../../test/fixtures";
import { eventTarget } from "./eventLinks";

const RESOURCE = "11111111-1111-4111-8111-111111111111";
const FIRST = "22222222-2222-4222-8222-222222222222";

function target(type: EventType, affected: string[] = [FIRST]) {
  return eventTarget(
    "p1",
    makeEvent({ type, project_id: "p1", resource_id: RESOURCE, affected_ids: affected }),
  );
}

describe("eventTarget", () => {
  it.each([
    ["project.changed", "project", "/projects/p1"],
    ["goal.changed", "goal", `/projects/p1/goals/${RESOURCE}`],
    ["epic.changed", "epic", `/projects/p1/epics/${RESOURCE}`],
    ["task.changed", "task", `/projects/p1/tasks/${RESOURCE}`],
    ["claim.changed", "task", `/projects/p1/tasks/${FIRST}`],
    ["session.recorded", "task", `/projects/p1/tasks/${FIRST}`],
    ["document.changed", "document", `/projects/p1/documents/${RESOURCE}`],
    ["submission.changed", "submission", `/projects/p1/submissions/${RESOURCE}`],
    ["review.recorded", "submission", `/projects/p1/submissions/${FIRST}`],
    ["task_type.changed", "settings", "/projects/p1/settings"],
  ] as const)("%s opens its %s", (type, kind, path) => {
    expect(target(type)).toEqual({ kind, path });
  });

  it("has no single page for a dependency", () => {
    expect(target("dependency.changed")).toBeNull();
  });

  it("links nothing when the affected ids are missing", () => {
    expect(target("claim.changed", [])).toBeNull();
    expect(target("review.recorded", [])).toBeNull();
  });
});
