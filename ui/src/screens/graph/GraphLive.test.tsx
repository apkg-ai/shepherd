import { http, HttpResponse } from "msw";
import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Eligibility } from "../../api/generated/model/eligibility";
import type { Event } from "../../api/generated/model/event";
import type { Graph } from "../../api/generated/model/graph";
import type { GraphNodesItem } from "../../api/generated/model/graphNodesItem";
import { INLINE_LIMIT } from "../../lib/useGraphLayout";
import { FakeEventSource } from "../../test/fakeEventSource";
import { FakeWorker } from "../../test/fakeWorker";
import {
  makeDependency,
  makeEpic,
  makeEvent,
  makeGoal,
  makeGraph,
  makeGraphNode,
  makeProject,
} from "../../test/fixtures";
import {
  documentListHandler,
  epicHandler,
  epicListHandler,
  goalHandler,
  projectHandler,
  sessionHandler,
  taskListHandler,
} from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const id = () => crypto.randomUUID();
const P = id();
const G = id();
const E1 = id();
const E2 = id();
const T1 = id();
const T2 = id();

const project = makeProject({ id: P, name: "Space Game" });
const goal = makeGoal({ id: G, project_id: P, title: "Combat" });
const epic = makeEpic({ id: E1, project_id: P, goal_id: G, title: "Rules" });

/** A scope's graph as the server holds it now, counting reads. */
function servedGraph(path: string, initial: Graph) {
  const served = { graph: initial, reads: 0 };
  const handler = http.get(path, () => {
    served.reads++;
    return HttpResponse.json(served.graph);
  });
  return { served, handler };
}

function emit(overrides: Partial<Event> & Pick<Event, "type">) {
  act(() => FakeEventSource.latest().change(makeEvent({ project_id: P, ...overrides })));
}

const node = (nodeId: string) => screen.getByTestId(`graph-node-${nodeId}`);

describe("live goal graph", () => {
  function renderGoal() {
    const { served, handler } = servedGraph(
      `*/api/v1/projects/${P}/goals/${G}/graph`,
      makeGraph({
        level: "epic",
        scope_id: G,
        nodes: [
          makeGraphNode({ id: E1, title: "Rules", status: "open" }),
          makeGraphNode({ id: E2, title: "Arena", status: "open" }),
        ],
      }),
    );
    renderRoute(`/projects/${P}/goals/${G}`, {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicListHandler([epic]),
        handler,
      ],
    });
    return served;
  }

  it("epic status change refreshes the active goal graph", async () => {
    const served = renderGoal();
    await screen.findByTestId("graph-canvas");
    expect(within(node(E1)).getByText("Open")).toBeInTheDocument();

    served.graph = {
      ...served.graph,
      nodes: served.graph.nodes.map((n) => (n.id === E1 ? { ...n, status: "active" } : n)),
    };
    emit({ type: "epic.changed", resource_id: E1, affected_ids: [G] });

    expect(await within(node(E1)).findByText("Active")).toBeInTheDocument();
    expect(served.reads).toBe(2);
  });

  it("epic dependency change refreshes the goal graph", async () => {
    const served = renderGoal();
    await screen.findByTestId("graph-canvas");

    served.graph = {
      ...served.graph,
      dependencies: [
        makeDependency({ project_id: P, level: "epic", dependent_id: E2, prerequisite_id: E1 }),
      ],
    };
    emit({ type: "dependency.changed", affected_ids: [E2, E1, G] });

    await waitFor(() => expect(served.reads).toBe(2));
  });
});

describe("live epic graph", () => {
  it("task status and dependency changes refresh the active epic graph", async () => {
    const { served, handler } = servedGraph(
      `*/api/v1/projects/${P}/epics/${E1}/graph`,
      makeGraph({
        level: "task",
        scope_id: E1,
        nodes: [
          makeGraphNode({ id: T1, title: "Parser", status: "open" }),
          makeGraphNode({ id: T2, title: "Lexer", status: "open" }),
        ],
      }),
    );
    renderRoute(`/projects/${P}/epics/${E1}`, {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler([]),
        documentListHandler([]),
        handler,
      ],
    });
    await screen.findByTestId("graph-canvas");
    expect(within(node(T1)).getByText("Open")).toBeInTheDocument();

    served.graph = {
      ...served.graph,
      nodes: served.graph.nodes.map((n) => (n.id === T1 ? { ...n, status: "active" } : n)),
    };
    emit({ type: "task.changed", resource_id: T1, affected_ids: [E1] });
    expect(await within(node(T1)).findByText("Active")).toBeInTheDocument();
    expect(served.reads).toBe(2);

    emit({ type: "dependency.changed", affected_ids: [T2, T1, E1] });
    await waitFor(() => expect(served.reads).toBe(3));
  });
});

const blocked: Pick<Eligibility, "can_execute" | "reasons"> = {
  can_execute: false,
  reasons: [{ code: "claimed", resource_id: T1, message: "Claimed" }],
};

/** An epic page whose graph holds a claimed task beside `others`. */
function renderClaimedTask(others: GraphNodesItem[]) {
  const free = makeGraphNode({ id: T1, title: "Parser", status: "active" });
  const { served, handler } = servedGraph(
    `*/api/v1/projects/${P}/epics/${E1}/graph`,
    makeGraph({
      level: "task",
      scope_id: E1,
      nodes: [{ ...free, eligibility: { ...free.eligibility, ...blocked } }, ...others],
    }),
  );
  renderRoute(`/projects/${P}/epics/${E1}`, {
    handlers: [
      sessionHandler(),
      projectHandler(project),
      goalHandler(goal),
      epicHandler(epic),
      taskListHandler([]),
      documentListHandler([]),
      handler,
    ],
  });
  const release = () => {
    served.graph = {
      ...served.graph,
      nodes: served.graph.nodes.map((n) => (n.id === T1 ? free : n)),
    };
    emit({ type: "claim.changed", action: "releaseClaim", affected_ids: [T1] });
  };
  return { served, release };
}

// Last in the file: the layout module keeps its worker for the file's lifetime.
describe("live graph above the inline layout limit", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("claim-only change refreshes the graph without relayout", async () => {
    vi.stubGlobal("Worker", FakeWorker);
    const { served, release } = renderClaimedTask(
      Array.from({ length: INLINE_LIMIT }, (_, i) => makeGraphNode({ title: `Task ${i}` })),
    );
    await screen.findByText("Laying out the graph…");
    const worker = FakeWorker.instances.at(-1)!;
    expect(worker.posted).toHaveLength(1);
    await act(async () => worker.respond());
    await screen.findByTestId("graph-canvas");

    release();

    await waitFor(() => expect(served.reads).toBe(2));
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(worker.posted).toHaveLength(0);
    expect(screen.getByTestId("graph-canvas")).toBeInTheDocument();
  });
});
