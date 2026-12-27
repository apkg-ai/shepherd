import { describe, expect, it } from "vitest";
import type { EventType } from "../../api/generated/model/eventType";
import { makeEvent } from "../../test/fixtures";
import { eventTarget, subjectTarget } from "./eventLinks";

const RESOURCE = "11111111-1111-4111-8111-111111111111";
const FIRST = "22222222-2222-4222-8222-222222222222";
const SECOND = "55555555-5555-4555-8555-555555555555";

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

describe("subjectTarget", () => {
  it.each([
    ["project.changed", "/projects/p1"],
    ["goal.changed", `/projects/p1/goals/${RESOURCE}`],
    ["epic.changed", `/projects/p1/epics/${RESOURCE}`],
    ["task.changed", `/projects/p1/tasks/${RESOURCE}`],
    ["document.changed", `/projects/p1/documents/${RESOURCE}`],
    ["task_type.changed", "/projects/p1/settings"],
  ] as const)("%s links the subject's own page", (type, path) => {
    expect(subjectTarget("p1", makeEvent({ type, project_id: "p1", resource_id: RESOURCE }))).toBe(
      path,
    );
  });

  it("links a claim's or session's subject to the task page", () => {
    expect(
      subjectTarget(
        "p1",
        makeEvent({ type: "claim.changed", project_id: "p1", affected_ids: [FIRST] }),
      ),
    ).toBe(`/projects/p1/tasks/${FIRST}`);
    expect(
      subjectTarget(
        "p1",
        makeEvent({ type: "session.recorded", project_id: "p1", affected_ids: [FIRST] }),
      ),
    ).toBe(`/projects/p1/tasks/${FIRST}`);
  });

  it("links a submission's or review's subject to the task page", () => {
    expect(
      subjectTarget(
        "p1",
        makeEvent({ type: "submission.changed", project_id: "p1", affected_ids: [FIRST] }),
      ),
    ).toBe(`/projects/p1/tasks/${FIRST}`);
    expect(
      subjectTarget(
        "p1",
        makeEvent({ type: "review.recorded", project_id: "p1", affected_ids: [FIRST, SECOND] }),
      ),
    ).toBe(`/projects/p1/tasks/${SECOND}`);
  });

  it("links nothing for a dependency, a missing task id or an unknown type", () => {
    expect(
      subjectTarget("p1", makeEvent({ type: "dependency.changed", project_id: "p1" })),
    ).toBeNull();
    expect(
      subjectTarget("p1", makeEvent({ type: "submission.changed", project_id: "p1" })),
    ).toBeNull();
    expect(
      subjectTarget("p1", makeEvent({ type: "future.type" as EventType, project_id: "p1" })),
    ).toBeNull();
  });
});
