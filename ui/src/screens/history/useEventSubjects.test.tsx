import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import type { Event } from "../../api/generated/model/event";
import type { EventType } from "../../api/generated/model/eventType";
import {
  makeDocument,
  makeEpic,
  makeEvent,
  makeGoal,
  makeProject,
  makeTask,
  makeTaskType,
} from "../../test/fixtures";
import {
  documentListHandler,
  epicListHandler,
  goalListHandler,
  projectHandler,
  server,
  taskListHandler,
  taskTypeListHandler,
} from "../../test/msw";
import { useEventSubjects } from "./useEventSubjects";

const PROJECT = makeProject({ id: "p1", name: "Space Game" });
const GOAL = makeGoal({ id: "g1", project_id: "p1", title: "Orbit" });
const EPIC = makeEpic({ id: "e1", project_id: "p1", title: "Flight" });
const TASK = makeTask({ id: "t1", project_id: "p1", title: "Fix the engine" });
const OTHER_TASK = makeTask({ id: "t2", project_id: "p1", title: "Warm the cache" });
const ENGINE = makeTask({ id: "t3", project_id: "p1", title: "Engine" });
const PHYSICS = makeEpic({ id: "e2", project_id: "p1", title: "Physics" });
const TYPE = makeTaskType({ id: "tt1", project_id: "p1", label: "Code" });
const DOCUMENT = makeDocument({ id: "d1", project_id: "p1", title: "Flight manual" });

function event(type: EventType, overrides: Partial<Event> = {}): Event {
  return makeEvent({ type, project_id: "p1", ...overrides });
}

function setup() {
  server.use(
    projectHandler(PROJECT),
    goalListHandler([GOAL]),
    epicListHandler([EPIC, PHYSICS]),
    taskListHandler([TASK, OTHER_TASK, ENGINE]),
    taskTypeListHandler([TYPE]),
    documentListHandler([DOCUMENT]),
  );
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(() => useEventSubjects("p1"), { wrapper });
}

/** Waits until every list has loaded, proven by one subject per list. */
async function loaded(result: { current: (event: Event) => string | undefined }) {
  await waitFor(() => {
    const subject = result.current;
    expect(subject(event("project.changed"))).toBe("Space Game");
    expect(subject(event("goal.changed", { resource_id: GOAL.id }))).toBe("Orbit");
    expect(subject(event("epic.changed", { resource_id: EPIC.id }))).toBe("Flight");
    expect(subject(event("task.changed", { resource_id: TASK.id }))).toBe("Fix the engine");
    expect(subject(event("task_type.changed", { resource_id: TYPE.id }))).toBe("Code");
    expect(subject(event("document.changed", { resource_id: DOCUMENT.id }))).toBe("Flight manual");
  });
}

describe("useEventSubjects", () => {
  it("names what each event type changed", async () => {
    const { result } = setup();
    await loaded(result);

    const subject = result.current;
    expect(subject(event("claim.changed", { affected_ids: [TASK.id] }))).toBe("Fix the engine");
    expect(subject(event("submission.changed", { affected_ids: [TASK.id] }))).toBe(
      "Fix the engine",
    );
    expect(subject(event("session.recorded", { affected_ids: [TASK.id] }))).toBe("Fix the engine");
    expect(subject(event("review.recorded", { affected_ids: ["s1", OTHER_TASK.id] }))).toBe(
      "Warm the cache",
    );
    expect(subject(event("dependency.changed", { affected_ids: [ENGINE.id, PHYSICS.id] }))).toBe(
      "Engine needs Physics",
    );
  });

  it("gives undefined for an id in no list and for an unknown type", async () => {
    const { result } = setup();
    await loaded(result);

    const subject = result.current;
    expect(subject(event("task.changed", { resource_id: "missing" }))).toBeUndefined();
    expect(
      subject(event("dependency.changed", { affected_ids: [ENGINE.id, "missing"] })),
    ).toBeUndefined();
    expect(subject(event("future.type" as EventType))).toBeUndefined();
  });
});
