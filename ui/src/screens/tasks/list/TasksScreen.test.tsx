import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Task } from "../../../api/generated/model/task";
import {
  agentListHandler,
  claimListHandler,
  epicListHandler,
  goalListHandler,
  problemResponse,
  projectHandler,
  sessionHandler,
  taskTypeListHandler,
} from "../../../test/msw";
import {
  makeActor,
  makeClaim,
  makeEpic,
  makeGoal,
  makePage,
  makeProject,
  makeTask,
  makeTaskType,
} from "../../../test/fixtures";
import { renderRoute } from "../../../test/test-utils";

const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const minutesAgo = (n: number) => new Date(Date.now() - n * 60_000).toISOString();

const project = makeProject({ id: "p1", name: "Shepherd" });
const goal1 = makeGoal({ id: "g1", project_id: "p1", title: "Alpha goal" });
const goal2 = makeGoal({ id: "g2", project_id: "p1", title: "Beta goal" });
const epic1 = makeEpic({ id: "e1", project_id: "p1", goal_id: "g1", title: "Alpha epic" });
const epic2 = makeEpic({ id: "e2", project_id: "p1", goal_id: "g1", title: "Beta epic" });
const epic3 = makeEpic({ id: "e3", project_id: "p1", goal_id: "g2", title: "Gamma epic" });
const codeType = makeTaskType({ key: "code", label: "Code" });
const researchType = makeTaskType({ key: "research", label: "Research" });

// Distinct updated_at stamps, so the newest-first order is observable.
const tasks = [
  makeTask({
    id: "t1",
    project_id: "p1",
    epic_id: "e1",
    title: "Write parser",
    type_key: "code",
    phase: "planning",
    updated_at: minutesAgo(60),
  }),
  makeTask({
    id: "t2",
    project_id: "p1",
    epic_id: "e2",
    title: "Research caching",
    type_key: "research",
    phase: "execution",
    updated_at: minutesAgo(50),
  }),
  makeTask({
    id: "t3",
    project_id: "p1",
    epic_id: "e1",
    title: "Review parser plan",
    type_key: "code",
    phase: "plan_review",
    updated_at: minutesAgo(40),
  }),
  makeTask({
    id: "t4",
    project_id: "p1",
    epic_id: "e3",
    title: "Parser work review",
    type_key: "code",
    phase: "work_review",
    updated_at: minutesAgo(30),
  }),
  makeTask({
    id: "t5",
    project_id: "p1",
    epic_id: "e2",
    title: "Old done task",
    type_key: "research",
    phase: "complete",
    status: "done",
    updated_at: minutesAgo(20),
  }),
  makeTask({
    id: "t6",
    project_id: "p1",
    epic_id: "e3",
    title: "Mystery legacy",
    type_key: "legacy",
    phase: "execution",
    updated_at: minutesAgo(10),
  }),
];

const claim = makeClaim({ id: "c1", task_id: "t4", actor_id: "a1" });

/** Tasks filtered by the `status` query and paged by `cursor`, as the API lists them. */
function tasksHandler(items: Task[], options: { pageSize?: number; failFirst?: boolean } = {}) {
  let failed = false;
  return http.get("*/api/v1/projects/:projectId/tasks", ({ request }) => {
    const params = new URL(request.url).searchParams;
    // The sidebar's review count also reads this list, with a status param.
    if (options.failFirst && params.get("status") === null && !failed) {
      failed = true;
      return problemResponse(500, "internal", { title: "Tasks unavailable" });
    }
    const status = params.get("status");
    const filtered = status ? items.filter((task) => task.status === status) : items;
    const start = Number(params.get("cursor") ?? 0);
    const end = start + Math.min(Number(params.get("limit") ?? 50), options.pageSize ?? 200);
    return HttpResponse.json(
      makePage(filtered.slice(start, end), end < filtered.length ? String(end) : undefined),
    );
  });
}

const handlers = [
  sessionHandler(),
  projectHandler(project),
  goalListHandler([goal1, goal2]),
  epicListHandler([epic1, epic2, epic3]),
  taskTypeListHandler([codeType, researchType]),
  agentListHandler([agent]),
  tasksHandler(tasks),
  claimListHandler([claim]),
];

/** The rendered row titles; retries while the table is missing or still changing. */
async function expectRows(expected: string[] | number) {
  await waitFor(() => {
    const links = within(screen.getByRole("table")).getAllByRole("link");
    if (typeof expected === "number") expect(links).toHaveLength(expected);
    else expect(links.map((link) => link.textContent)).toEqual(expected);
  });
}

async function expectResult(text: string) {
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent(text));
}

describe("TasksScreen", () => {
  it("renders breadcrumbs, the title and one row per active task, newest first", async () => {
    renderRoute("/projects/p1/tasks", { handlers });

    const breadcrumbs = await screen.findByRole("navigation", { name: "Breadcrumb" });
    expect(within(breadcrumbs).getByRole("link", { name: "Projects" })).toBeInTheDocument();
    expect(within(breadcrumbs).getByRole("link", { name: "Shepherd" })).toBeInTheDocument();
    expect(within(breadcrumbs).getByText("Tasks")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Tasks" })).toBeInTheDocument();

    await expectRows([
      "Mystery legacy",
      "Parser work review",
      "Review parser plan",
      "Research caching",
      "Write parser",
    ]);
    await expectResult("5 of 6 tasks");
  });

  it("defaults to Status Active and Phase Any, with facet counts", async () => {
    renderRoute("/projects/p1/tasks", { handlers });

    const status = await screen.findByRole("group", { name: "Status" });
    // The visible label names the group through aria-labelledby, not a hidden aria-label.
    const labelId = status.getAttribute("aria-labelledby");
    expect(labelId).toBeTruthy();
    expect(document.getElementById(labelId!)).toHaveTextContent(/^Status$/);
    expect(within(status).getByRole("button", { name: "Active 5" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(status).getByRole("button", { name: "Done 1" })).toBeInTheDocument();
    expect(within(status).getByRole("button", { name: "All 6" })).toBeInTheDocument();

    const phase = screen.getByRole("group", { name: "Phase" });
    expect(within(phase).getByRole("button", { name: "Any 5" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(phase).getByRole("button", { name: "Planning 1" })).toBeInTheDocument();
    expect(within(phase).getByRole("button", { name: "Plan review 1" })).toBeInTheDocument();
    expect(within(phase).getByRole("button", { name: "Execution 2" })).toBeInTheDocument();
    expect(within(phase).getByRole("button", { name: "Work review 1" })).toBeInTheDocument();
    // The done task is excluded by the active status filter.
    expect(within(phase).getByRole("button", { name: "Complete 0" })).toBeInTheDocument();
  });

  it("typing in the search box filters the rows and sets ?q=", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/tasks", { handlers });

    await user.type(await screen.findByRole("searchbox", { name: "Search tasks" }), "parser");

    await expectRows(["Parser work review", "Review parser plan", "Write parser"]);
    await expectResult("3 of 6 tasks");
    await waitFor(() => expect(router.state.location.search).toBe("?q=parser"));
  });

  it("pre-fills the search box from ?q= and filters on load", async () => {
    renderRoute("/projects/p1/tasks?q=parser", { handlers });

    expect(await screen.findByRole("searchbox", { name: "Search tasks" })).toHaveValue("parser");
    await expectRows(["Parser work review", "Review parser plan", "Write parser"]);
  });

  it("selecting a phase sets ?phase= and shows only those rows", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/tasks", { handlers });

    const phase = await screen.findByRole("group", { name: "Phase" });
    // The facet count says 1, and clicking shows exactly that row.
    expect(within(phase).getByRole("button", { name: "Work review 1" })).toBeInTheDocument();
    await user.click(within(phase).getByRole("button", { name: /^Work review/ }));

    await expectRows(["Parser work review"]);
    await waitFor(() => expect(router.state.location.search).toBe("?phase=work_review"));
    expect(
      within(screen.getByRole("group", { name: "Phase" })).getByRole("button", {
        name: /^Work review/,
      }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  it("selecting a type and an epic sets ?type= and ?epic=", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/tasks", { handlers });

    await user.selectOptions(await screen.findByRole("combobox", { name: "Type" }), "code");
    await expectRows(["Parser work review", "Review parser plan", "Write parser"]);
    await waitFor(() => expect(router.state.location.search).toBe("?type=code"));

    await user.selectOptions(screen.getByRole("combobox", { name: "Epic" }), "e1");
    await expectRows(["Review parser plan", "Write parser"]);
    await waitFor(() => expect(router.state.location.search).toBe("?type=code&epic=e1"));
  });

  it("treats a custom task type keyed all as a type, not as Any type", async () => {
    const user = userEvent.setup();
    const allType = makeTaskType({ key: "all", label: "All hands" });
    const allTask = makeTask({
      id: "t-all",
      project_id: "p1",
      epic_id: "e1",
      title: "Plan the offsite",
      type_key: "all",
      updated_at: minutesAgo(1),
    });
    const { router } = renderRoute("/projects/p1/tasks", {
      handlers: [
        taskTypeListHandler([codeType, researchType, allType]),
        tasksHandler([allTask, ...tasks]),
        ...handlers,
      ],
    });

    await user.selectOptions(await screen.findByRole("combobox", { name: "Type" }), "all");
    await expectRows(["Plan the offsite"]);
    await waitFor(() => expect(router.state.location.search).toBe("?type=all"));
  });

  it("preselects the type and epic carried in the URL", async () => {
    renderRoute("/projects/p1/tasks?epic=e1&type=code", { handlers });

    expect(await screen.findByRole("combobox", { name: "Type" })).toHaveValue("code");
    expect(screen.getByRole("combobox", { name: "Epic" })).toHaveValue("e1");
    await expectRows(["Review parser plan", "Write parser"]);
  });

  it("falls back to Any epic for an unknown ?epic=", async () => {
    renderRoute("/projects/p1/tasks?epic=bogus", { handlers });

    expect(await screen.findByRole("combobox", { name: "Epic" })).toHaveValue("all");
    await expectRows(5);
  });

  it("clears every filter in one navigation and empties the search box", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/tasks", { handlers });
    await expectRows(5);

    expect(screen.queryByRole("button", { name: "Clear filters" })).not.toBeInTheDocument();

    await user.type(screen.getByRole("searchbox", { name: "Search tasks" }), "parser");
    await user.click(
      within(screen.getByRole("group", { name: "Phase" })).getByRole("button", {
        name: /^Planning/,
      }),
    );
    await expectRows(["Write parser"]);
    expect(screen.getAllByRole("button", { name: "Clear filters" })).toHaveLength(1);

    await user.click(screen.getByRole("button", { name: "Clear filters" }));

    await waitFor(() => expect(router.state.location.search).toBe(""));
    await waitFor(() =>
      expect(screen.getByRole("searchbox", { name: "Search tasks" })).toHaveValue(""),
    );
    expect(
      within(screen.getByRole("group", { name: "Phase" })).getByRole("button", { name: /^Any/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      within(screen.getByRole("group", { name: "Status" })).getByRole("button", {
        name: /^Active/,
      }),
    ).toHaveAttribute("aria-pressed", "true");
    await expectRows(5);
    expect(screen.queryByRole("button", { name: "Clear filters" })).not.toBeInTheDocument();
  });

  it("shows the claiming agent with a claim-until title", async () => {
    renderRoute("/projects/p1/tasks", { handlers });

    await screen.findByRole("row", { name: /Parser work review/ });
    await waitFor(() => {
      const row = screen.getByRole("row", { name: /Parser work review/ });
      expect(within(row).getByText("builder (agent)")).toHaveAttribute(
        "title",
        expect.stringContaining("Claimed until"),
      );
    });
  });

  it("shows the where and type cells, with the raw key for an unknown type", async () => {
    renderRoute("/projects/p1/tasks", { handlers });

    const known = await screen.findByRole("row", { name: /Write parser/ });
    expect(
      within(known).getByRole("cell", { name: "Alpha goal › Alpha epic" }),
    ).toBeInTheDocument();
    expect(within(known).getByRole("cell", { name: "Code" })).toBeInTheDocument();

    const unknown = screen.getByRole("row", { name: /Mystery legacy/ });
    expect(within(unknown).getByRole("cell", { name: "legacy" })).toBeInTheDocument();
    expect(
      within(unknown).getByRole("cell", { name: "Beta goal › Gamma epic" }),
    ).toBeInTheDocument();
  });

  it("shows an empty state when the project has no tasks", async () => {
    renderRoute("/projects/p1/tasks", { handlers: [tasksHandler([]), ...handlers] });

    expect(await screen.findByText("No tasks yet")).toBeInTheDocument();
    expect(
      screen.getByText("Tasks are created inside an epic: open an epic and choose New task."),
    ).toBeInTheDocument();
  });

  it("shows a no-match state with the one Clear filters button", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/tasks?q=zzz", { handlers });

    expect(await screen.findByText("No tasks match these filters.")).toBeInTheDocument();
    await expectResult("0 of 6 tasks");
    expect(screen.getAllByRole("button", { name: "Clear filters" })).toHaveLength(1);

    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    await expectRows(5);
  });

  it("reports a tasks list that fails to load and recovers on Retry", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/tasks", {
      handlers: [tasksHandler(tasks, { failFirst: true }), ...handlers],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Tasks unavailable");
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await expectRows(5);
  });

  it("still renders the table when the claims list fails", async () => {
    renderRoute("/projects/p1/tasks", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/claims", () =>
          problemResponse(500, "internal", { title: "Claims unavailable" }),
        ),
        ...handlers,
      ],
    });

    const row = await screen.findByRole("row", { name: /Parser work review/ });
    expect(within(row).getByText("—")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await expectRows(5);
  });

  it("loads every page of a long task list", async () => {
    // Done tasks fill the first page, so the total proves paging while only the active subset renders.
    const many = [
      ...Array.from({ length: 200 }, (_, i) =>
        makeTask({
          id: `t${i}`,
          project_id: "p1",
          epic_id: "e1",
          title: `Task ${i}`,
          status: "done",
        }),
      ),
      makeTask({ id: "t200", project_id: "p1", epic_id: "e1", title: "Task 200" }),
    ];
    renderRoute("/projects/p1/tasks", { handlers: [tasksHandler(many), ...handlers] });

    await expectResult("1 of 201 tasks");
    await expectRows(["Task 200"]);
    expect(
      within(screen.getByRole("group", { name: "Status" })).getByRole("button", {
        name: "Done 200",
      }),
    ).toBeInTheDocument();
  });

  it("renders 200 rows at a time and resets the count when a filter changes", async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 250 }, (_, i) =>
      makeTask({ id: `t${i}`, project_id: "p1", epic_id: "e1", title: `Task ${i}` }),
    );
    renderRoute("/projects/p1/tasks", { handlers: [tasksHandler(many), ...handlers] });

    await expectResult("250 of 250 tasks");
    await expectRows(200);

    await user.click(screen.getByRole("button", { name: "Show 50 more" }));
    await expectRows(250);
    expect(screen.queryByRole("button", { name: /Show .* more/ })).not.toBeInTheDocument();

    // A filter change remounts the table, back to the first 200 rows.
    await user.click(
      within(screen.getByRole("group", { name: "Status" })).getByRole("button", { name: /^All/ }),
    );
    await expectRows(200);
    expect(screen.getByRole("button", { name: "Show 50 more" })).toBeInTheDocument();
  });
});
