import { http, HttpResponse } from "msw";
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  sessionHandler,
  projectHandler,
  goalHandler,
  epicListHandler,
  goalGraphHandler,
  problemResponse,
} from "../../test/msw";
import {
  makeProject,
  makeGoal,
  makeEpic,
  makeGraphNode,
  makeDependency,
  makeGraph,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";
import { FakeWorker } from "../../test/fakeWorker";
import { INLINE_LIMIT } from "../../lib/useGraphLayout";

const project = makeProject({ id: "p1", name: "Test Project" });
const goal = makeGoal({ id: "g1", project_id: "p1", title: "Test Goal" });

const nodeA = makeGraphNode({ id: "n1", title: "Node A", status: "open" });
const nodeB = makeGraphNode({ id: "n2", title: "Node B", status: "active" });
const dep = makeDependency({
  id: "d1",
  project_id: "p1",
  level: "epic",
  dependent_id: "n2",
  prerequisite_id: "n1",
});

const epics = [
  makeEpic({ id: "n1", project_id: "p1", goal_id: "g1", title: "Node A", status: "open" }),
  makeEpic({ id: "n2", project_id: "p1", goal_id: "g1", title: "Node B", status: "active" }),
];

const graphWithNodes = makeGraph({
  level: "epic",
  scope_id: "g1",
  nodes: [nodeA, nodeB],
  dependencies: [dep],
});

const emptyGraph = makeGraph({ level: "epic", scope_id: "g1", nodes: [], dependencies: [] });

const baseHandlers = [sessionHandler(), projectHandler(project), goalHandler(goal)];

function viewGroup() {
  return screen.getByRole("group", { name: "View" });
}

describe("GraphScreen", () => {
  it("renders graph toolbar when graph data loads", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(graphWithNodes)],
    });

    const toolbar = await screen.findByRole("group", { name: "Graph controls" });
    expect(toolbar).toBeInTheDocument();
    expect(within(viewGroup()).getByRole("button", { name: "Graph" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("leaves an empty graph to the scope's own empty state", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(emptyGraph)],
    });

    expect(await screen.findByText("No epics yet")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Graph controls" })).not.toBeInTheDocument();
  });

  it("toggles between graph and cards views through the View switch", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(graphWithNodes)],
    });

    const toolbar = await screen.findByRole("group", { name: "Graph controls" });
    expect(toolbar).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Zoom in" })).toBeInTheDocument();

    await user.click(within(viewGroup()).getByRole("button", { name: "Cards" }));

    expect(await screen.findByText("Node A")).toBeInTheDocument();
    expect(screen.getByText("Node B")).toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();
    expect(new URLSearchParams(router.state.location.search).get("view")).toBe("cards");

    await user.click(within(viewGroup()).getByRole("button", { name: "Graph" }));

    expect(await screen.findByTestId("graph-canvas")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Zoom in" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Zoom out" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Reset layout" })).toBeInTheDocument();
    expect(new URLSearchParams(router.state.location.search).get("view")).toBeNull();
  });

  it("renders the cards on first paint at ?view=cards", async () => {
    renderRoute("/projects/p1/goals/g1?view=cards", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(graphWithNodes)],
    });

    expect(await screen.findByText("Node A")).toBeInTheDocument();
    expect(screen.getByText("Node B")).toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();
    expect(within(viewGroup()).getByRole("button", { name: "Cards" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("shows graph_too_large fallback when server rejects", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        ...baseHandlers,
        epicListHandler(epics),
        http.get("*/api/v1/projects/:projectId/goals/:goalId/graph", () =>
          HttpResponse.json(
            {
              type: "urn:shepherd:error:graph_too_large",
              title: "Graph too large",
              status: 422,
            },
            { status: 422, headers: { "Content-Type": "application/problem+json" } },
          ),
        ),
      ],
    });

    expect(
      await screen.findByText("This graph is too large to display. Use the cards view instead."),
    ).toBeInTheDocument();
    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(screen.getByText("Node A")).toBeInTheDocument();
  });

  it("shows the cards without the alert when a too-large graph is opened at ?view=cards", async () => {
    renderRoute("/projects/p1/goals/g1?view=cards", {
      handlers: [
        ...baseHandlers,
        epicListHandler(epics),
        http.get("*/api/v1/projects/:projectId/goals/:goalId/graph", () =>
          HttpResponse.json(
            {
              type: "urn:shepherd:error:graph_too_large",
              title: "Graph too large",
              status: 422,
            },
            { status: 422, headers: { "Content-Type": "application/problem+json" } },
          ),
        ),
      ],
    });

    expect(await screen.findByText("Node A")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows error state when graph query fails", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        ...baseHandlers,
        epicListHandler(epics),
        http.get("*/api/v1/projects/:projectId/goals/:goalId/graph", () =>
          problemResponse(500, "internal-error", { title: "Graph Error" }),
        ),
      ],
    });

    expect(await screen.findByText("Graph Error")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("add dependency button is disabled when no node selected", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(graphWithNodes)],
    });

    const addBtn = await screen.findByRole("button", { name: "Add dependency" });
    expect(addBtn).toBeDisabled();
  });

  it("cards view shows status filter and cards", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(graphWithNodes)],
    });

    await screen.findByRole("group", { name: "Graph controls" });
    await user.click(within(viewGroup()).getByRole("button", { name: "Cards" }));

    expect(await screen.findByRole("group", { name: "Filter by status" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Node A/ })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Node B/ })).toBeInTheDocument();
  });
});

// Last in the file: the layout module keeps its worker for the file's lifetime.
describe("GraphScreen with a graph above the inline layout limit", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("shows the list while the graph lays out off the main thread, then the graph", async () => {
    FakeWorker.instances = [];
    vi.stubGlobal("Worker", FakeWorker);
    const nodes = Array.from({ length: INLINE_LIMIT }, (_, i) =>
      makeGraphNode({ id: `big${i}`, title: `Big ${i}` }),
    );
    const large = makeGraph({ level: "epic", scope_id: "g1", nodes, dependencies: [] });
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler(epics), goalGraphHandler(large)],
    });

    expect(await screen.findByText("Laying out the graph…")).toHaveAttribute("role", "status");
    expect(await screen.findByText("Node A")).toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();

    await act(async () => FakeWorker.instances[0]!.respond());

    expect(await screen.findByTestId("graph-canvas")).toBeInTheDocument();
    expect(screen.queryByText("Laying out the graph…")).not.toBeInTheDocument();
  });
});
