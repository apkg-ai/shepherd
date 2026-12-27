import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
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

function viewGroup() {
  return screen.getByRole("group", { name: "View" });
}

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

  it("opens on the tree view with no view param and renders no graph canvas", async () => {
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
      handlers: [...baseHandlers, goalListHandler(goals)],
    });

    expect(await screen.findByRole("group", { name: "Tree view" })).toBeInTheDocument();
    expect(screen.getByText(/Combat system/)).toBeInTheDocument();
    expect(screen.getByText(/Economy/)).toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();
    expect(within(viewGroup()).getByRole("button", { name: "Tree" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("switches between tree, graph and cards through the View group", async () => {
    const user = userEvent.setup();
    const goals = [
      makeGoal({
        id: "g1",
        project_id: "p1",
        title: "Combat system",
        epic_counts: { total: 3, done: 1, cancelled: 0, waived: 0 },
      }),
    ];
    const { router } = renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler(goals), goalGraphHandler()],
    });

    await screen.findByRole("group", { name: "Tree view" });

    await user.click(within(viewGroup()).getByRole("button", { name: "Graph" }));
    expect(await screen.findByTestId("graph-canvas")).toBeInTheDocument();
    expect(new URLSearchParams(router.state.location.search).get("view")).toBe("graph");

    await user.click(within(viewGroup()).getByRole("button", { name: "Cards" }));
    expect(await screen.findByRole("link", { name: /Combat system/ })).toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();
    expect(new URLSearchParams(router.state.location.search).get("view")).toBe("cards");

    await user.click(within(viewGroup()).getByRole("button", { name: "Tree" }));
    expect(await screen.findByRole("group", { name: "Tree view" })).toBeInTheDocument();
    expect(new URLSearchParams(router.state.location.search).get("view")).toBeNull();
  });

  it("opens the cards directly at ?view=cards", async () => {
    const goals = [makeGoal({ id: "g1", project_id: "p1", title: "Combat system" })];
    renderRoute("/projects/p1?view=cards", {
      handlers: [...baseHandlers, goalListHandler(goals), goalGraphHandler()],
    });

    expect(await screen.findByRole("link", { name: /Combat system/ })).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Tree view" })).not.toBeInTheDocument();
    expect(screen.queryByTestId("graph-canvas")).not.toBeInTheDocument();
    expect(within(viewGroup()).getByRole("button", { name: "Cards" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("shows Hide completed in the tree and graph views but not in cards", async () => {
    const user = userEvent.setup();
    const goals = [
      makeGoal({ id: "g1", project_id: "p1", title: "Combat system" }),
      makeGoal({ id: "g2", project_id: "p1", title: "Economy", completed: true }),
    ];
    const { router } = renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler(goals), goalGraphHandler()],
    });

    const checkbox = await screen.findByRole("checkbox", { name: "Hide completed" });
    expect(checkbox).not.toBeChecked();
    expect(await screen.findByText(/Economy/)).toBeInTheDocument();

    await user.click(checkbox);
    expect(new URLSearchParams(router.state.location.search).get("completed")).toBe("hide");
    await waitFor(() => expect(screen.queryByText(/Economy/)).not.toBeInTheDocument());

    await user.click(within(viewGroup()).getByRole("button", { name: "Graph" }));
    expect(await screen.findByRole("checkbox", { name: "Hide completed" })).toBeChecked();

    await user.click(within(viewGroup()).getByRole("button", { name: "Cards" }));
    expect(screen.queryByRole("checkbox", { name: "Hide completed" })).not.toBeInTheDocument();
  });

  it("says every goal is completed when Hide completed hides them all", async () => {
    const goals = [makeGoal({ id: "g2", project_id: "p1", title: "Economy", completed: true })];
    renderRoute("/projects/p1?completed=hide", {
      handlers: [...baseHandlers, goalListHandler(goals)],
    });

    expect(
      await screen.findByText("Every goal is completed. Clear Hide completed to show them."),
    ).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "Hide completed" })).toBeChecked();
    expect(screen.queryByText(/Economy/)).not.toBeInTheDocument();
  });

  it("shows empty state with CTA when no goals, with the panel's groups empty", async () => {
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler([])],
    });

    expect(await screen.findByText("No goals yet")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Create your first goal/ })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Needs attention" })).toBeInTheDocument();
    expect(await screen.findByText("No reviews are waiting for you.")).toBeInTheDocument();
    expect(screen.getByText("Nothing is blocked.")).toBeInTheDocument();
    expect(screen.getByText("No one is working on a task right now.")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "View" })).not.toBeInTheDocument();
  });

  it("goal links to goal detail in the tree view", async () => {
    const goal = makeGoal({ id: "g1", project_id: "p1", title: "Combat" });
    renderRoute("/projects/p1", {
      handlers: [...baseHandlers, goalListHandler([goal]), goalGraphHandler()],
    });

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
      await user.click(await screen.findByRole("link", { name: new RegExp(goal) }));
      expect(await screen.findByRole("heading", { name: goal })).toBeInTheDocument();
      await user.click(
        within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
          name: "Cards",
        }),
      );
      expect(await screen.findByRole("link", { name: new RegExp(own) })).toBeInTheDocument();
      expect(screen.queryByText(other)).not.toBeInTheDocument();
      await user.click(
        within(screen.getByRole("navigation", { name: "Breadcrumb" })).getByRole("link", {
          name: "Space Game",
        }),
      );
      expect(await screen.findByRole("group", { name: "Tree view" })).toBeInTheDocument();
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

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );
    expect(await screen.findByRole("button", { name: /^All/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    await user.click(screen.getByRole("button", { name: /^Done/ }));
    const params = new URLSearchParams(router.state.location.search);
    expect(params.get("view")).toBe("cards");
    expect(params.get("status")).toBe("done");
  });
});
