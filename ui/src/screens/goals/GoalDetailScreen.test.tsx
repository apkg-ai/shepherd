import { http } from "msw";
import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  sessionHandler,
  projectHandler,
  goalHandler,
  epicListHandler,
  goalGraphHandler,
  problemResponse,
} from "../../test/msw";
import userEvent from "@testing-library/user-event";
import { makeProject, makeGoal, makeEpic, makeGraph, makeGraphNode } from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const goal = makeGoal({
  id: "g1",
  project_id: "p1",
  title: "Combat system",
  epic_counts: { total: 2, done: 1, cancelled: 0, waived: 0 },
});

const baseHandlers = [
  sessionHandler(),
  projectHandler(project),
  goalHandler(goal),
  goalGraphHandler(),
];

describe("GoalDetailScreen", () => {
  it("shows goal title, breadcrumbs, and epic count", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler([])],
    });

    expect(await screen.findByRole("heading", { name: "Combat system" })).toBeInTheDocument();
    expect(screen.getByText("1 of 2 epics done")).toBeInTheDocument();
    const breadcrumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(breadcrumb).getByRole("link", { name: "Space Game" })).toHaveAttribute(
      "href",
      "/projects/p1",
    );
    expect(within(breadcrumb).getByRole("link", { name: "Projects" })).toHaveAttribute("href", "/");
  });

  it("shows empty epic state with hint", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler([])],
    });

    expect(await screen.findByText("No epics yet")).toBeInTheDocument();
    expect(screen.getByText("Epics will appear here once created.")).toBeInTheDocument();
  });

  it("opens the graph of a goal whose epics are all archived", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicListHandler([]),
        goalGraphHandler(makeGraph({ nodes: [makeGraphNode({ title: "Archived epic" })] })),
      ],
    });

    expect(await screen.findByTestId("graph-canvas")).toBeInTheDocument();
    expect(screen.queryByText("No epics yet")).not.toBeInTheDocument();
  });

  it("shows epic cards with status and task count in cards view", async () => {
    const user = userEvent.setup();
    const epics = [
      makeEpic({
        id: "e1",
        project_id: "p1",
        goal_id: "g1",
        title: "Damage model",
        status: "active",
        task_counts: { total: 3, done: 1, cancelled: 0, waived: 0 },
      }),
      makeEpic({
        id: "e2",
        project_id: "p1",
        goal_id: "g1",
        title: "Targeting",
        status: "open",
        task_counts: { total: 1, done: 0, cancelled: 0, waived: 0 },
      }),
    ];
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        goalGraphHandler(
          makeGraph({
            nodes: epics.map((epic) => makeGraphNode({ id: epic.id, title: epic.title })),
          }),
        ),
        ...baseHandlers,
        epicListHandler(epics),
      ],
    });

    await screen.findByRole("heading", { name: "Combat system" });
    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );

    expect(await screen.findByText("Damage model")).toBeInTheDocument();
    expect(screen.getByText("Targeting")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Damage model/ })).toBeInTheDocument();
    expect(screen.getByText("3 tasks")).toBeInTheDocument();
  });

  it("has edit and new epic links in the page header", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [...baseHandlers, epicListHandler([])],
    });

    const editButton = await screen.findByRole("link", { name: /edit/i });
    expect(editButton).toHaveAttribute("href", "/projects/p1/goals/g1/edit");

    const newEpicButton = screen.getByRole("link", { name: /New epic/i });
    expect(newEpicButton).toHaveAttribute("href", "/projects/p1/goals/g1/epics/new");
  });

  it("shows error state when project fetch fails", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        sessionHandler(),
        http.get("/api/v1/projects/p1", () =>
          problemResponse(500, "internal-error", { title: "Project Error" }),
        ),
        goalHandler(goal),
        epicListHandler([]),
      ],
    });

    expect(await screen.findByText("Project Error")).toBeInTheDocument();
  });

  it("shows error state when epic list fails", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        http.get("/api/v1/projects/:projectId/epics", () =>
          problemResponse(500, "internal-error", { title: "Epic Error" }),
        ),
      ],
    });

    expect(await screen.findByText("Epic Error")).toBeInTheDocument();
  });

  it("shows error state when goal fetch fails", async () => {
    renderRoute("/projects/p1/goals/g1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        http.get("/api/v1/projects/:projectId/goals/g1", () =>
          problemResponse(500, "internal-error", { title: "Server Error" }),
        ),
        epicListHandler([]),
        goalGraphHandler(),
      ],
    });

    expect(await screen.findByText("Server Error")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("carries the status filter in the URL", async () => {
    const user = userEvent.setup();
    const epics = [
      makeEpic({ id: "e1", project_id: "p1", goal_id: "g1", title: "Damage model" }),
      makeEpic({ id: "e2", project_id: "p1", goal_id: "g1", title: "Targeting", status: "done" }),
    ];
    const { router } = renderRoute("/projects/p1/goals/g1?status=all", {
      handlers: [
        goalGraphHandler(
          makeGraph({
            nodes: epics.map((epic) => makeGraphNode({ id: epic.id, title: epic.title })),
          }),
        ),
        ...baseHandlers,
        epicListHandler(epics),
      ],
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
