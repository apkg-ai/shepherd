import { http, HttpResponse } from "msw";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  makeEpic,
  makeGoal,
  makeGraph,
  makeGraphNode,
  makePage,
  makeProject,
} from "../../test/fixtures";
import {
  sessionHandler,
  projectHandler,
  goalListHandler,
  goalGraphHandler,
  goalHandler,
  problemResponse,
} from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game", description: "A galactic adventure" });

const baseHandlers = [sessionHandler(), projectHandler(project)];

describe("ProjectOverviewScreen", () => {
  it("shows project title and breadcrumbs", async () => {
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler([])],
    });

    expect(await screen.findByRole("heading", { name: "Space Game" })).toBeInTheDocument();
    const breadcrumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(breadcrumb).getByRole("link", { name: "Projects" })).toHaveAttribute("href", "/");
  });

  it("keeps only New goal in the page header actions", async () => {
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler([])],
    });

    await screen.findByRole("heading", { name: "Space Game" });
    const header = screen.getByRole("main").querySelector("header");
    expect(header).not.toBeNull();
    const actions = within(header as HTMLElement);
    expect(actions.queryByRole("link", { name: "Review" })).not.toBeInTheDocument();
    expect(actions.queryByRole("link", { name: "Knowledge" })).not.toBeInTheDocument();
    expect(actions.queryByRole("link", { name: "History" })).not.toBeInTheDocument();
    expect(actions.queryByRole("link", { name: "Settings" })).not.toBeInTheDocument();
    expect(actions.getByRole("link", { name: "New goal" })).toHaveAttribute(
      "href",
      "/projects/p1/goals/new",
    );
  });

  it("marks an archived project", async () => {
    renderRoute("/projects/p1", {
      handlers: [
        sessionHandler(),
        projectHandler({ ...project, archived: true }),
        goalListHandler([]),
      ],
    });

    expect(await screen.findByRole("heading", { name: "Space Game Archived" })).toBeInTheDocument();
  });

  it("shows goals in table view", async () => {
    const user = userEvent.setup();
    const goals = [
      makeGoal({
        id: "g1",
        project_id: "p1",
        title: "Combat system",
        epic_counts: { total: 3, done: 1, cancelled: 0, waived: 0 },
      }),
      makeGoal({
        id: "g2",
        project_id: "p1",
        title: "Economy",
        epic_counts: { total: 1, done: 0, cancelled: 0, waived: 0 },
      }),
    ];
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler(goals), goalGraphHandler()],
    });

    await user.click(await screen.findByRole("button", { name: /Table view/ }));

    expect(await screen.findByText(/Combat system/)).toBeInTheDocument();
    expect(screen.getByText(/Economy/)).toBeInTheDocument();
  });

  it("navigates between graph, table, and list views", async () => {
    const user = userEvent.setup();
    const goals = [
      makeGoal({
        id: "g1",
        project_id: "p1",
        title: "Combat system",
        epic_counts: { total: 3, done: 1, cancelled: 0, waived: 0 },
      }),
    ];
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler(goals), goalGraphHandler()],
    });

    // Graph is the default view; the table toggle is labeled by its destination.
    await user.click(await screen.findByRole("button", { name: "Table view" }));

    expect(await screen.findByRole("button", { name: "List view" })).toBeInTheDocument();
    expect(await screen.findByText(/Combat system/)).toBeInTheDocument();

    // From table mode, "List view" must go to the list — not back to the graph.
    await user.click(screen.getByRole("button", { name: "List view" }));
    expect(await screen.findByRole("button", { name: "Table view" })).toBeInTheDocument();
    expect(screen.getByText("Combat system")).toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Graph view" }));
    expect(await screen.findByTestId("graph-canvas")).toBeInTheDocument();
  });

  it("shows empty state with CTA when no goals", async () => {
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler([])],
    });

    expect(await screen.findByText("No goals yet")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Create your first goal/ })).toBeInTheDocument();
  });

  it("goal links to goal detail in table view", async () => {
    const user = userEvent.setup();
    const goal = makeGoal({ id: "g1", project_id: "p1", title: "Combat" });
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler([goal]), goalGraphHandler()],
    });

    await user.click(await screen.findByRole("button", { name: /Table view/ }));

    const link = await screen.findByRole("link", { name: /Combat/ });
    expect(link).toHaveAttribute("href", "/projects/p1/goals/g1");
  });

  it("shows error state when goal list fails", async () => {
    renderRoute("/projects/p1", {
      handlers: [
        ...baseHandlers,
        http.get("/api/v1/projects/:projectId/goals", () =>
          problemResponse(500, "internal-error", { title: "Server Error" }),
        ),
      ],
    });

    expect(await screen.findByText("Server Error")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("shows error state when project fetch fails", async () => {
    renderRoute("/projects/p1", {
      handlers: [
        sessionHandler(),
        http.get("/api/v1/projects/p1", () =>
          problemResponse(404, "not_found", { title: "Not found" }),
        ),
        goalListHandler([]),
      ],
    });

    expect(await screen.findByText("Not found")).toBeInTheDocument();
  });

  it("a project with two goals navigates to each goal and its own epics", async () => {
    const user = userEvent.setup();
    const goals = [
      makeGoal({ id: "g1", project_id: "p1", title: "Combat system" }),
      makeGoal({ id: "g2", project_id: "p1", title: "Economy" }),
    ];
    const epics = [
      makeEpic({ id: "e1", project_id: "p1", goal_id: "g1", title: "Damage model" }),
      makeEpic({ id: "e2", project_id: "p1", goal_id: "g2", title: "Trade routes" }),
    ];
    const ofGoal = (goalId: unknown) => epics.filter((epic) => epic.goal_id === goalId);
    renderRoute("/projects/p1", {
      handlers: [
        ...baseHandlers,
        goalListHandler(goals),
        ...goals.map(goalHandler),
        http.get("/api/v1/projects/:projectId/epics", ({ request }) =>
          HttpResponse.json(makePage(ofGoal(new URL(request.url).searchParams.get("goal_id")))),
        ),
        http.get("*/api/v1/projects/:projectId/goals/:goalId/graph", ({ params }) =>
          HttpResponse.json(
            makeGraph({
              nodes: ofGoal(params.goalId).map((epic) =>
                makeGraphNode({ id: epic.id, title: epic.title }),
              ),
            }),
          ),
        ),
      ],
    });

    for (const [goal, own, other] of [
      ["Combat system", "Damage model", "Trade routes"],
      ["Economy", "Trade routes", "Damage model"],
    ]) {
      await user.click(await screen.findByRole("button", { name: /Table view/ }));
      await user.click(await screen.findByRole("link", { name: new RegExp(goal) }));
      expect(await screen.findByRole("heading", { name: goal })).toBeInTheDocument();
      await user.click(await screen.findByRole("button", { name: /List view/ }));
      expect(await screen.findByRole("link", { name: new RegExp(own) })).toBeInTheDocument();
      expect(screen.queryByText(other)).not.toBeInTheDocument();
      await user.click(
        within(screen.getByRole("navigation", { name: "Breadcrumb" })).getByRole("link", {
          name: "Space Game",
        }),
      );
    }
  });

  it("carries the status filter in the URL", async () => {
    const user = userEvent.setup();
    const goals = [
      makeGoal({ id: "g1", project_id: "p1", title: "Combat system" }),
      makeGoal({ id: "g2", project_id: "p1", title: "Economy", completed: true }),
    ];
    const { router } = renderRoute("/projects/p1?status=all", {
      handlers: [...baseHandlers, goalListHandler(goals), goalGraphHandler()],
    });

    await user.click(await screen.findByRole("button", { name: "List view" }));
    expect(await screen.findByRole("button", { name: /^All/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    await user.click(screen.getByRole("button", { name: /^Done/ }));
    expect(router.state.location.search).toBe("?status=done");
  });
});
