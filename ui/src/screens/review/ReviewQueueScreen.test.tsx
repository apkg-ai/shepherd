import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Epic } from "../../api/generated/model/epic";
import type { Task } from "../../api/generated/model/task";
import {
  agentListHandler,
  epicHandler,
  goalHandler,
  problemResponse,
  projectHandler,
  sessionHandler,
  submissionListHandler,
  taskHandler,
} from "../../test/msw";
import {
  makeActor,
  makeEpic,
  makeGoal,
  makePage,
  makeProject,
  makeSubmission,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const minutesAgo = (n: number) => new Date(Date.now() - n * 60_000).toISOString();

const goal = makeGoal({ id: "g1", project_id: "p1", title: "Goal title" });
const epic = makeEpic({ id: "e1", project_id: "p1", goal_id: "g1", title: "Epic title" });
const proposedEpic = makeEpic({
  id: "e2",
  project_id: "p1",
  goal_id: "g1",
  title: "Proposed epic",
  status: "proposed",
  created_at: minutesAgo(30),
});
const older = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", title: "Older task" });
const newer = makeTask({ id: "t2", project_id: "p1", epic_id: "e1", title: "Newer task" });
const agentTask = makeTask({ id: "t3", project_id: "p1", epic_id: "e1", title: "Agent task" });
const proposedTask = makeTask({
  id: "t8",
  project_id: "p1",
  epic_id: "e1",
  title: "Proposed task",
  status: "proposed",
  created_at: minutesAgo(40),
});

const submissions = [
  makeSubmission({
    id: "s2",
    task_id: "t2",
    kind: "plan",
    producer_id: "a1",
    created_at: minutesAgo(1),
  }),
  makeSubmission({
    id: "s1",
    task_id: "t1",
    kind: "plan",
    producer_id: "a1",
    created_at: minutesAgo(9),
  }),
  makeSubmission({
    id: "s3",
    task_id: "t3",
    kind: "plan",
    policy: "agent",
    producer_id: "a1",
    created_at: minutesAgo(5),
  }),
  makeSubmission({
    id: "s4",
    task_id: "t1",
    kind: "work",
    producer_id: "a1",
    created_at: minutesAgo(3),
  }),
];

/** A list that honours the `status` filter, as the proposal queries rely on it. */
function statusListHandler(path: string, items: (Epic | Task)[]) {
  return http.get(`*/api/v1/projects/:projectId/${path}`, ({ request }) => {
    const status = new URL(request.url).searchParams.get("status");
    return HttpResponse.json(makePage(items.filter((item) => !status || item.status === status)));
  });
}

const handlers = [
  sessionHandler(),
  agentListHandler([agent]),
  projectHandler(makeProject({ id: "p1", name: "Shepherd" })),
  submissionListHandler(submissions),
  goalHandler(goal),
  epicHandler(epic),
  taskHandler(older),
  taskHandler(newer),
  taskHandler(agentTask),
  statusListHandler("epics", [proposedEpic, epic]),
  statusListHandler("tasks", [proposedTask, older]),
];

const panel = () => screen.findByRole("tabpanel");
const linkTitles = async () =>
  (await within(await panel()).findAllByRole("link")).map((link) => link.textContent);

describe("ReviewQueueScreen", () => {
  it("counts every row across the three tabs in the Waiting for group", async () => {
    renderRoute("/projects/p1/review", { handlers });

    const group = await screen.findByRole("group", { name: "Waiting for" });
    expect(await within(group).findByRole("button", { name: "You 5" })).toBeInTheDocument();
    expect(within(group).getByRole("button", { name: "Agents 1" })).toBeInTheDocument();
    expect(within(group).getByRole("button", { name: "Anyone 6" })).toBeInTheDocument();
  });

  it("counts each tab under the current filter", async () => {
    renderRoute("/projects/p1/review", { handlers });

    expect(await screen.findByRole("tab", { name: "Proposals 2" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("tab", { name: "Plans 2" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Work 1" })).toBeInTheDocument();
  });

  it("keeps the filter group in the document on every tab", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/review", { handlers });

    await screen.findByRole("group", { name: "Waiting for" });
    for (const name of [/^Proposals/, /^Plans/, /^Work/]) {
      await user.click(screen.getByRole("tab", { name }));
      expect(screen.getByRole("group", { name: "Waiting for" })).toBeInTheDocument();
    }
  });

  it("selecting Agents updates the URL and empties the proposals tab", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/review", { handlers });

    await user.click(await screen.findByRole("button", { name: /^Agents/ }));

    expect(await screen.findByRole("tab", { name: "Proposals 0" })).toBeInTheDocument();
    expect(router.state.location.search).toBe("?policy=agent");
    expect(
      await screen.findByText("Proposals are always decided by you; choose You to see them."),
    ).toBeInTheDocument();
  });

  it("shows an agent-policy row's reviewer under Agents and Anyone, oldest first", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/review?tab=plans&policy=agent", { handlers });

    const row = await screen.findByRole("row", { name: /Agent task/ });
    expect(within(row).getByRole("cell", { name: "An agent" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /^Anyone/ }));

    const anyoneRow = await screen.findByRole("row", { name: /Agent task/ });
    expect(within(anyoneRow).getByRole("cell", { name: "An agent" })).toBeInTheDocument();
    expect(await linkTitles()).toEqual(["Older task", "Agent task", "Newer task"]);
  });

  it("shows plan rows with kind, where, from, reviewer and waiting", async () => {
    renderRoute("/projects/p1/review?tab=plans", { handlers });

    const row = await screen.findByRole("row", { name: /Older task/ });
    expect(within(row).getByRole("cell", { name: "Plan" })).toBeInTheDocument();
    expect(
      await within(row).findByRole("cell", { name: "Goal title › Epic title" }),
    ).toBeInTheDocument();
    expect(await within(row).findByRole("cell", { name: "builder (agent)" })).toBeInTheDocument();
    expect(within(row).getByRole("cell", { name: "You" })).toBeInTheDocument();
    const time = await within(row).findByText(/ago$/);
    expect(time.tagName).toBe("TIME");
    expect(time).toHaveAttribute("datetime", submissions[1]?.created_at);
    expect(await linkTitles()).toEqual(["Older task", "Newer task"]);
  });

  it("lists the epic and task proposals in one table, oldest first", async () => {
    renderRoute("/projects/p1/review", { handlers });

    // The task proposal is older than the epic proposal, though epics are listed first.
    const links = await within(await panel()).findAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(["Proposed task", "Proposed epic"]);
    expect(links[0]).toHaveAttribute("href", "/projects/p1/tasks/t8");
    expect(links[1]).toHaveAttribute("href", "/projects/p1/epics/e2");
  });

  it("selects the tab and policy carried in the URL on load", async () => {
    renderRoute("/projects/p1/review?tab=work&policy=all", { handlers });

    expect(await screen.findByRole("tab", { name: /^Work/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("button", { name: /^Anyone/ })).toHaveAttribute("aria-pressed", "true");
    expect(await within(await panel()).findByRole("link", { name: /Older task/ })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s4",
    );
  });

  it("switches to work with the keyboard and keeps the choice in the URL", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/review?tab=plans", { handlers });

    await user.click(await screen.findByRole("tab", { name: /^Plans/ }));
    await user.keyboard("{ArrowRight}");

    expect(screen.getByRole("tab", { name: /^Work/ })).toHaveFocus();
    expect(await within(await panel()).findByRole("link", { name: /Older task/ })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s4",
    );
    expect(router.state.location.search).toBe("?tab=work");
  });

  it("ignores unknown tab and policy values", async () => {
    renderRoute("/projects/p1/review?tab=bogus&policy=bogus", { handlers });

    expect(await screen.findByRole("tab", { name: /^Proposals/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("button", { name: /^You/ })).toHaveAttribute("aria-pressed", "true");
  });

  it("says when nothing awaits review", async () => {
    renderRoute("/projects/p1/review?tab=work&policy=agent", { handlers });

    expect(await screen.findByText("No work awaiting review")).toBeInTheDocument();
  });

  it("says when nothing is proposed", async () => {
    renderRoute("/projects/p1/review", {
      handlers: [statusListHandler("epics", []), statusListHandler("tasks", []), ...handlers],
    });

    expect(await screen.findByText("No proposals awaiting review")).toBeInTheDocument();
  });

  it("caps a very long queue at its oldest submissions and pages the table", async () => {
    const user = userEvent.setup();
    // Newest first, as the API lists them: q0 is the newest, q1000 the oldest.
    const many = Array.from({ length: 1001 }, (_, i) =>
      makeSubmission({ id: `q${i}`, task_id: "t1", kind: "work", created_at: minutesAgo(i) }),
    );
    renderRoute("/projects/p1/review?tab=work", {
      handlers: [submissionListHandler(many, 200), ...handlers],
    });

    expect(
      await screen.findByText("Showing the oldest 1000 pending submissions."),
    ).toBeInTheDocument();
    const links = () => within(screen.getByRole("tabpanel")).getAllByRole("link");
    await waitFor(() => expect(links()).toHaveLength(200));
    expect(links()[0]).toHaveAttribute("href", "/projects/p1/submissions/q1000");

    await user.click(screen.getByRole("button", { name: "Show 200 more" }));
    await waitFor(() => expect(links()).toHaveLength(400));

    // Switching tab remounts the table, back to the first 200 rows.
    await user.click(screen.getByRole("tab", { name: /^Plans/ }));
    await user.click(screen.getByRole("tab", { name: /^Work/ }));
    await waitFor(() => expect(links()).toHaveLength(200));
    expect(screen.getByRole("button", { name: "Show 200 more" })).toBeInTheDocument();

    // The notice belongs to the submission tabs; proposals never show it.
    await user.click(screen.getByRole("tab", { name: /^Proposals/ }));
    expect(
      await within(await panel()).findByRole("link", { name: /Proposed task/ }),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("Showing the oldest 1000 pending submissions."),
    ).not.toBeInTheDocument();
  });

  it("says when a task title cannot load instead of loading forever", async () => {
    renderRoute("/projects/p1/review?tab=work", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/tasks/t1", () =>
          problemResponse(500, "internal", { title: "Down" }),
        ),
        ...handlers,
      ],
    });

    expect(await screen.findAllByText("Task details could not be loaded")).not.toHaveLength(0);
    expect(screen.queryByText("Loading task…")).not.toBeInTheDocument();
  });

  it("reports a queue that fails to load and retries the failed source", async () => {
    const user = userEvent.setup();
    // The sidebar's count query also reads submissions, but with a policy param.
    let failed = false;
    renderRoute("/projects/p1/review?tab=plans", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
          const params = new URL(request.url).searchParams;
          if (params.get("policy") === null && !failed) {
            failed = true;
            return problemResponse(500, "internal", { title: "Queue unavailable" });
          }
          return HttpResponse.json(makePage(submissions));
        }),
        ...handlers,
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Queue unavailable");
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("link", { name: /Older task/ })).toBeInTheDocument();
  });

  it("reports proposals that fail to load", async () => {
    renderRoute("/projects/p1/review", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/tasks", () =>
          problemResponse(500, "internal", { title: "Tasks unavailable" }),
        ),
        ...handlers,
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Tasks unavailable");
  });
});
