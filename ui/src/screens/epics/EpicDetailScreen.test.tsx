import { http, HttpResponse } from "msw";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  sessionHandler,
  projectHandler,
  problemResponse,
  goalHandler,
  epicHandler,
  taskListHandler,
  taskTypeListHandler,
  epicGraphHandler,
  pagedListHandler,
  documentListHandler,
  agentListHandler,
} from "../../test/msw";
import {
  makeProject,
  makeGoal,
  makeEpic,
  makeTask,
  makeTaskType,
  makeLearning,
  makePage,
  makeGraph,
  makeGraphNode,
  makeDocument,
  makeEvent,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const goal = makeGoal({ id: "g1", project_id: "p1", title: "Combat" });
const epic = makeEpic({
  id: "e1",
  project_id: "p1",
  goal_id: "g1",
  title: "Combat rules",
  description: "All combat rule logic",
  status: "active",
  task_counts: { total: 3, done: 1, cancelled: 0, waived: 0 },
});

// The graph holds every listed task, as the API does.
function graphOf(tasks: { id: string; title: string }[]) {
  return makeGraph({
    level: "task",
    nodes: tasks.map((task) => makeGraphNode({ id: task.id, title: task.title })),
  });
}

const baseHandlers = [
  sessionHandler(),
  agentListHandler([]),
  projectHandler(project),
  goalHandler(goal),
  epicHandler(epic),
  taskListHandler([]),
  epicGraphHandler(),
];

describe("EpicDetailScreen", () => {
  it("shows the epic's own history in its timeline", async () => {
    const queries: string[] = [];
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        ...baseHandlers,
        http.get("*/api/v1/projects/:projectId/history", ({ request }) => {
          queries.push(new URL(request.url).search);
        }),
        pagedListHandler("*/api/v1/projects/:projectId/history", [
          makeEvent({ type: "epic.changed", project_id: "p1", action: "blockEpic", reason: "Art" }),
        ]),
      ],
    });

    const timeline = await screen.findByRole("region", { name: "Timeline" });
    expect(await within(timeline).findByText("Epic blocked")).toBeInTheDocument();
    expect(within(timeline).getByText("Art")).toBeInTheDocument();
    expect(queries).toContain("?resource_id=e1");
    expect(
      within(timeline)
        .getAllByRole("heading", { level: 3 })
        .map((heading) => heading.textContent),
    ).toEqual(["Timeline"]);
    expect(within(timeline).getAllByRole("heading", { level: 4 }).length).toBeGreaterThan(0);
  });

  it("shows epic title and breadcrumbs", async () => {
    renderRoute("/projects/p1/epics/e1", { handlers: baseHandlers });

    expect(await screen.findByRole("heading", { name: "Combat rules" })).toBeInTheDocument();
    const breadcrumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(breadcrumb).getByRole("link", { name: "Projects" })).toHaveAttribute("href", "/");
    expect(within(breadcrumb).getByRole("link", { name: "Space Game" })).toHaveAttribute(
      "href",
      "/projects/p1",
    );
    expect(within(breadcrumb).getByRole("link", { name: "Combat" })).toHaveAttribute(
      "href",
      "/projects/p1/goals/g1",
    );
  });

  it("shows status badge", async () => {
    renderRoute("/projects/p1/epics/e1", { handlers: baseHandlers });

    expect(await screen.findByText("Active")).toBeInTheDocument();
  });

  it("shows progress counts when tasks exist", async () => {
    renderRoute("/projects/p1/epics/e1", { handlers: baseHandlers });

    expect(await screen.findByText("1 of 3 tasks done")).toBeInTheDocument();
  });

  it("shows edit and new task links in the page header", async () => {
    renderRoute("/projects/p1/epics/e1", { handlers: baseHandlers });

    expect(await screen.findByRole("link", { name: "Edit" })).toHaveAttribute(
      "href",
      "/projects/p1/epics/e1/edit",
    );

    expect(screen.getByRole("link", { name: "New task" })).toHaveAttribute(
      "href",
      "/projects/p1/epics/e1/tasks/new",
    );
  });

  it("shows empty state when no tasks", async () => {
    renderRoute("/projects/p1/epics/e1", { handlers: baseHandlers });

    expect(await screen.findByText("No tasks yet")).toBeInTheDocument();
    expect(screen.getByText("Tasks will appear here once created.")).toBeInTheDocument();
  });

  it("opens the graph of an epic whose tasks are all archived", async () => {
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler([]),
        epicGraphHandler(
          makeGraph({ level: "task", nodes: [makeGraphNode({ title: "Archived task" })] }),
        ),
      ],
    });

    expect(await screen.findByTestId("graph-canvas")).toBeInTheDocument();
    expect(screen.queryByText("No tasks yet")).not.toBeInTheDocument();
  });

  it("shows eligibility panel", async () => {
    const epicWithReasons = makeEpic({
      ...epic,
      eligibility: {
        can_plan: true,
        can_execute: false,
        can_review: false,
        reasons: [
          {
            code: "epic_prerequisite",
            resource_id: "e2",
            message: "Prerequisite epic not complete",
          },
        ],
        allowed_actions: [],
      },
    });

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epicWithReasons),
        taskListHandler([]),
        epicGraphHandler(),
      ],
    });

    expect(await screen.findByText("Eligibility")).toBeInTheDocument();
    expect(
      screen.getByText("Open for planning: execution waits for the epic prerequisites below."),
    ).toBeInTheDocument();
    expect(screen.getByText("Prerequisite epic not complete")).toBeInTheDocument();
  });

  it("shows task cards with status badges in list view", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({
        id: "t1",
        project_id: "p1",
        epic_id: "e1",
        title: "Implement targeting",
        status: "active",
      }),
      makeTask({
        id: "t2",
        project_id: "p1",
        epic_id: "e1",
        title: "Add damage model",
        status: "open",
      }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );

    expect(await screen.findByText("Implement targeting")).toBeInTheDocument();
    expect(screen.getByText("Add damage model")).toBeInTheDocument();
  });

  it("marks a runs-last task on its card and leaves other types unmarked", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({
        id: "t1",
        project_id: "p1",
        epic_id: "e1",
        title: "Write the memory",
        type_key: "memory",
        status: "open",
      }),
      makeTask({
        id: "t2",
        project_id: "p1",
        epic_id: "e1",
        title: "Normal work",
        type_key: "code",
        status: "open",
      }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        taskTypeListHandler([
          makeTaskType({ id: "tt1", key: "memory", label: "Memory", runs_last: true }),
          makeTaskType({ id: "tt2", key: "code", label: "Code" }),
        ]),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );

    const memoryCard = await screen.findByRole("link", { name: /Write the memory/ });
    expect(await within(memoryCard).findByText("Runs last")).toBeInTheDocument();
    const codeCard = screen.getByRole("link", { name: /Normal work/ });
    expect(within(codeCard).queryByText("Runs last")).not.toBeInTheDocument();
  });

  it("badges a task whose runs-last type is archived", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({
        id: "t1",
        project_id: "p1",
        epic_id: "e1",
        title: "Write the memory",
        type_key: "memory",
        status: "open",
      }),
    ];
    const types = [
      makeTaskType({ id: "tt1", key: "memory", label: "Memory", runs_last: true, archived: true }),
      makeTaskType({ id: "tt2", key: "code", label: "Code" }),
    ];
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        taskListHandler(tasks),
        // Like the API: archived types only come back when asked for.
        http.get("*/api/v1/projects/:projectId/task-types", ({ request }) => {
          const includeArchived =
            new URL(request.url).searchParams.get("include_archived") === "true";
          return HttpResponse.json(
            makePage(includeArchived ? types : types.filter((type) => !type.archived)),
          );
        }),
        epicGraphHandler(graphOf(tasks)),
        ...baseHandlers,
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );

    const card = await screen.findByRole("link", { name: /Write the memory/ });
    expect(await within(card).findByText("Runs last")).toBeInTheDocument();
  });

  it("shows the epic's learnings, linking each to its task's loaded title", async () => {
    const tasks = [
      makeTask({
        id: "t1",
        project_id: "p1",
        epic_id: "e1",
        title: "Implement targeting",
        status: "open",
      }),
    ];
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        taskListHandler(tasks),
        http.get("*/api/v1/projects/:projectId/epics/:epicId/learnings", () =>
          HttpResponse.json(
            makePage([
              makeLearning({ session_id: "s1", task_id: "t1", body: "Keep retries idempotent." }),
            ]),
          ),
        ),
        ...baseHandlers,
      ],
    });

    const region = await screen.findByRole("region", { name: "Epic learnings" });
    expect(await within(region).findByText("Keep retries idempotent.")).toBeInTheDocument();
    expect(within(region).getByRole("link", { name: "Implement targeting" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t1",
    );
  });

  it("notes on the epic page when memory is off", async () => {
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        projectHandler(
          makeProject({
            id: "p1",
            name: "Space Game",
            settings: { ...project.settings, memory: false },
          }),
        ),
        ...baseHandlers,
      ],
    });

    const region = await screen.findByRole("region", { name: "Epic learnings" });
    expect(
      await within(region).findByText(/Memory is off for this project, so tasks do not receive/),
    ).toBeInTheDocument();
  });

  it("shows error when epic fails to load", async () => {
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        http.get("/api/v1/projects/:projectId/epics/e1", () =>
          problemResponse(500, "internal-error", { title: "Epic Error" }),
        ),
        taskListHandler([]),
      ],
    });

    expect(await screen.findByText("Epic Error")).toBeInTheDocument();
  });

  it("shows error when project fails to load", async () => {
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        http.get("/api/v1/projects/p1", () =>
          problemResponse(500, "internal-error", { title: "Project Error" }),
        ),
        taskListHandler([]),
      ],
    });

    expect(await screen.findByText("Project Error")).toBeInTheDocument();
  });

  it("default filter hides done/cancelled tasks in list view", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Active task", status: "open" }),
      makeTask({
        id: "t2",
        project_id: "p1",
        epic_id: "e1",
        title: "Cancelled task",
        status: "cancelled",
      }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );

    expect(await screen.findByText("Active task")).toBeInTheDocument();
    expect(screen.queryByText("Cancelled task")).not.toBeInTheDocument();
  });

  it("Done filter shows only done/cancelled tasks", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Active task", status: "open" }),
      makeTask({
        id: "t2",
        project_id: "p1",
        epic_id: "e1",
        title: "Done task",
        status: "done",
      }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );
    await screen.findByText("Active task");
    await user.click(screen.getByRole("button", { name: /Done/ }));

    expect(await screen.findByText("Done task")).toBeInTheDocument();
    expect(screen.queryByText("Active task")).not.toBeInTheDocument();
  });

  it("All filter shows everything", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Active task", status: "open" }),
      makeTask({
        id: "t2",
        project_id: "p1",
        epic_id: "e1",
        title: "Done task",
        status: "done",
      }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );
    await screen.findByText("Active task");
    await user.click(screen.getByRole("button", { name: /All/ }));

    expect(await screen.findByText("Active task")).toBeInTheDocument();
    expect(screen.getByText("Done task")).toBeInTheDocument();
  });

  it("shows no-results message when filter matches nothing", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Active task", status: "open" }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );
    await screen.findByText("Active task");
    await user.click(screen.getByRole("button", { name: /Done/ }));

    expect(await screen.findByText("No items match this filter.")).toBeInTheDocument();
  });

  it("says a filter has no loaded matches yet and loads the next page", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Shipped", status: "done" }),
      makeTask({ id: "t2", project_id: "p1", epic_id: "e1", title: "Still open", status: "open" }),
    ];

    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        pagedListHandler("/api/v1/projects/:projectId/tasks", tasks, 1),
        epicGraphHandler(graphOf(tasks)),
      ],
    });

    await user.click(
      within(await screen.findByRole("group", { name: "View" })).getByRole("button", {
        name: "Cards",
      }),
    );
    expect(await screen.findByText("No loaded items match this filter yet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Active/ })).toHaveTextContent("0+");
    await user.click(screen.getByRole("button", { name: "Load more" }));

    expect(await screen.findByText("Still open")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Active/ })).toHaveTextContent("1");
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
  });

  it("shows error when goal fails to load", async () => {
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        epicHandler(epic),
        http.get("/api/v1/projects/:projectId/goals/g1", () =>
          problemResponse(500, "internal-error", { title: "Goal Error" }),
        ),
        taskListHandler([]),
      ],
    });

    expect(await screen.findByText("Goal Error")).toBeInTheDocument();
  });

  it("shows error when tasks fail to load", async () => {
    renderRoute("/projects/p1/epics/e1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        http.get("/api/v1/projects/:projectId/tasks", () =>
          problemResponse(500, "internal-error", { title: "Tasks Error" }),
        ),
      ],
    });

    expect(await screen.findByText("Tasks Error")).toBeInTheDocument();
  });

  it("lists the epic's documents and links to a new one", async () => {
    const own = makeDocument({
      id: "d1",
      owner_kind: "epic",
      owner_id: "e1",
      title: "Rules brief",
    });
    const other = makeDocument({ owner_kind: "epic", owner_id: "e2", title: "Other brief" });
    renderRoute("/projects/p1/epics/e1", {
      handlers: [documentListHandler([own, other]), ...baseHandlers],
    });

    const section = await screen.findByRole("region", { name: "Documents" });
    expect(await within(section).findByRole("link", { name: /Rules brief/ })).toHaveAttribute(
      "href",
      "/projects/p1/documents/d1",
    );
    expect(within(section).queryByText("Other brief")).not.toBeInTheDocument();
    expect(within(section).getByRole("link", { name: "New document" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/new?owner_kind=epic&owner_id=e1",
    );
  });

  it("carries the status filter in the URL", async () => {
    const user = userEvent.setup();
    const tasks = [
      makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Active task", status: "open" }),
      makeTask({ id: "t2", project_id: "p1", epic_id: "e1", title: "Done task", status: "done" }),
    ];
    const { router } = renderRoute("/projects/p1/epics/e1?status=all", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        goalHandler(goal),
        epicHandler(epic),
        taskListHandler(tasks),
        epicGraphHandler(graphOf(tasks)),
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
