import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import {
  makeActor,
  makeClaim,
  makeEpic,
  makeGoal,
  makePage,
  makeSubmission,
  makeTask,
} from "../../test/fixtures";
import {
  agentListHandler,
  epicHandler,
  goalHandler,
  problemResponse,
  server,
  sessionHandler,
  taskHandler,
} from "../../test/msw";
import { QUEUE_CAP } from "../review/useReviewQueue";
import { NeedsAttention } from "./NeedsAttention";

const PROJECT_ID = "p1";
const minutesAgo = (n: number) => new Date(Date.now() - n * 60_000).toISOString();
const minutesAhead = (n: number) => new Date(Date.now() + n * 60_000).toISOString();

const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });

function renderPanel() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  server.use(sessionHandler(), agentListHandler([agent]));
  return render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter>
        <NeedsAttention projectId={PROJECT_ID} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

/** Tasks and epics filtered by the list's `status` query, as the API lists them. */
function listHandler<T extends { status: string }>(path: string, items: T[]) {
  return http.get(path, ({ request }) => {
    const status = new URL(request.url).searchParams.get("status");
    const filtered = status ? items.filter((item) => item.status === status) : items;
    return HttpResponse.json(makePage(filtered));
  });
}

describe("NeedsAttention waiting group", () => {
  it("lists a proposed task and a human work submission, oldest first, with links", async () => {
    const task = makeTask({
      id: "t1",
      project_id: PROJECT_ID,
      title: "Proposed task",
      status: "proposed",
      created_at: minutesAgo(60),
    });
    const workTask = makeTask({
      id: "t2",
      project_id: PROJECT_ID,
      epic_id: "e1",
      title: "Worked task",
      created_at: minutesAgo(50),
    });
    const epic = makeEpic({ id: "e1", project_id: PROJECT_ID, goal_id: "g1", title: "Epic" });
    const goal = makeGoal({ id: "g1", project_id: PROJECT_ID, title: "Goal" });
    // Older than the proposal, so the cross-tab re-sort must lift it above the proposal row.
    const submission = makeSubmission({
      id: "s1",
      kind: "work",
      policy: "human",
      status: "pending",
      task_id: "t2",
      created_at: minutesAgo(90),
    });
    const agentSubmission = makeSubmission({
      id: "s2",
      kind: "work",
      policy: "agent",
      status: "pending",
      task_id: "t2",
      created_at: minutesAgo(20),
    });
    server.use(
      listHandler(`*/api/v1/projects/:projectId/tasks`, [task, workTask]),
      listHandler(`*/api/v1/projects/:projectId/epics`, [epic]),
      http.get(`*/api/v1/projects/:projectId/submissions`, ({ request }) => {
        const status = new URL(request.url).searchParams.get("status");
        const items = [submission, agentSubmission].filter((s) => !status || s.status === status);
        return HttpResponse.json(makePage(items));
      }),
      taskHandler(workTask),
      epicHandler(epic),
      goalHandler(goal),
    );
    renderPanel();

    const group = await screen.findByRole("heading", { name: "Waiting for you (2)" });
    const section = group.closest("section")!;
    // The submission's title arrives through the task detail query, after the queue itself.
    await within(section).findByRole("link", { name: "Worked task" });
    const list = within(section).getByRole("list");
    const rows = within(list).getAllByRole("link");
    // Oldest first across tabs: the work submission (90 min ago) precedes the proposal (60 min ago).
    expect(rows.map((link) => link.textContent)).toEqual(["Worked task", "Proposed task"]);
    expect(rows[0]).toHaveAttribute("href", `/projects/${PROJECT_ID}/submissions/s1`);
    expect(rows[1]).toHaveAttribute("href", `/projects/${PROJECT_ID}/tasks/t1`);
    const items = within(list).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent(/Work · /);
    expect(items[1]).toHaveTextContent(/Task proposal · /);
    const times = list.querySelectorAll("time");
    expect(times).toHaveLength(2);
    expect(times[0]).toHaveAttribute("dateTime", submission.created_at);
    expect(times[1]).toHaveAttribute("dateTime", task.created_at);
  });

  it("shows the first 5 rows, then Show all reveals the rest", async () => {
    const tasks = Array.from({ length: 7 }, (_, i) =>
      makeTask({
        id: `t${i}`,
        project_id: PROJECT_ID,
        title: `Proposal ${i}`,
        status: "proposed",
        created_at: minutesAgo(60 - i),
      }),
    );
    server.use(listHandler(`*/api/v1/projects/:projectId/tasks`, tasks));
    renderPanel();

    const group = await screen.findByRole("heading", { name: "Waiting for you (7)" });
    const section = group.closest("section")!;
    const rowLinks = () => within(within(section).getByRole("list")).getAllByRole("link");
    expect(rowLinks()).toHaveLength(5);

    const user = userEvent.setup();
    await user.click(within(section).getByRole("button", { name: "Show all (7)" }));
    expect(rowLinks()).toHaveLength(7);
  });

  it("links to the review queue's first non-empty tab, defaulting to no tab", async () => {
    const workTask = makeTask({ id: "t2", project_id: PROJECT_ID, epic_id: "e1", title: "T" });
    const submission = makeSubmission({
      id: "s1",
      kind: "work",
      policy: "human",
      status: "pending",
      task_id: "t2",
    });
    server.use(
      http.get(`*/api/v1/projects/:projectId/submissions`, () =>
        HttpResponse.json(makePage([submission])),
      ),
      taskHandler(workTask),
      epicHandler(makeEpic({ id: "e1", project_id: PROJECT_ID, goal_id: "g1" })),
      goalHandler(makeGoal({ id: "g1", project_id: PROJECT_ID })),
    );
    const { unmount } = renderPanel();

    await screen.findByRole("heading", { name: "Waiting for you (1)" });
    const queueLink = screen.getByRole("link", { name: "Open the review queue" });
    expect(queueLink).toHaveAttribute("href", `/projects/${PROJECT_ID}/review?tab=work`);
    unmount();

    const proposal = makeTask({
      id: "t9",
      project_id: PROJECT_ID,
      title: "Proposal",
      status: "proposed",
    });
    server.use(listHandler(`*/api/v1/projects/:projectId/tasks`, [proposal, workTask]));
    renderPanel();

    await screen.findByRole("heading", { name: "Waiting for you (2)" });
    const plainLink = screen.getByRole("link", { name: "Open the review queue" });
    expect(plainLink).toHaveAttribute("href", `/projects/${PROJECT_ID}/review`);
  });
});

describe("NeedsAttention blocked group", () => {
  it("lists blocked open tasks and epics with reasons, and leaves out closed ones", async () => {
    const blockedTask = makeTask({
      id: "t1",
      project_id: PROJECT_ID,
      title: "Blocked task",
      status: "open",
      blocks: [{ actor_id: "a1", reason: "Waiting on art", created_at: minutesAgo(10) }],
    });
    const doneTask = makeTask({
      id: "t2",
      project_id: PROJECT_ID,
      title: "Done task",
      status: "done",
      blocks: [{ actor_id: "a1", reason: "Old block", created_at: minutesAgo(5) }],
    });
    const cancelledTask = makeTask({
      id: "t3",
      project_id: PROJECT_ID,
      title: "Cancelled task",
      status: "cancelled",
      blocks: [{ actor_id: "a1", reason: "Old block", created_at: minutesAgo(4) }],
    });
    const blockedEpic = makeEpic({
      id: "e1",
      project_id: PROJECT_ID,
      goal_id: "g1",
      title: "Blocked epic",
      status: "open",
      blocks: [{ actor_id: "a1", reason: "Waiting on a decision", created_at: minutesAgo(20) }],
    });
    server.use(
      listHandler(`*/api/v1/projects/:projectId/tasks`, [blockedTask, doneTask, cancelledTask]),
      listHandler(`*/api/v1/projects/:projectId/epics`, [blockedEpic]),
    );
    renderPanel();

    const group = await screen.findByRole("heading", { name: "Blocked (2)" });
    const section = group.closest("section")!;
    // Newest block first: the task (10 min ago) precedes the epic (20 min ago).
    const links = within(section).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(["Blocked task", "Blocked epic"]);
    expect(links[0]).toHaveAttribute("href", `/projects/${PROJECT_ID}/tasks/t1`);
    expect(links[1]).toHaveAttribute("href", `/projects/${PROJECT_ID}/epics/e1`);
    expect(within(section).getByText("Waiting on art")).toBeInTheDocument();
    expect(within(section).getByText("Waiting on a decision")).toBeInTheDocument();
    expect(within(section).queryByText("Done task")).not.toBeInTheDocument();
    expect(within(section).queryByText("Cancelled task")).not.toBeInTheDocument();
    // Each row keeps its block time in a <time> element on the meta line under the reason.
    const items = within(section).getAllByRole("listitem");
    expect(items[0].querySelector("time")).toHaveAttribute(
      "dateTime",
      blockedTask.blocks[0]!.created_at,
    );
    expect(items[1].querySelector("time")).toHaveAttribute(
      "dateTime",
      blockedEpic.blocks[0]!.created_at,
    );
  });
});

describe("NeedsAttention claims group", () => {
  it("shows actor, phase and expiry, soonest first, and falls back for unlisted tasks", async () => {
    const task = makeTask({ id: "t1", project_id: PROJECT_ID, title: "Claimed task" });
    const soon = makeClaim({
      id: "c1",
      task_id: "t1",
      actor_id: "a1",
      phase: "execute",
      expires_at: minutesAhead(30),
    });
    const later = makeClaim({
      id: "c2",
      task_id: "t1",
      actor_id: "a1",
      phase: "plan",
      expires_at: minutesAhead(90),
    });
    const unknown = makeClaim({
      id: "c3",
      task_id: "1234abcd-0000-0000-0000-000000000000",
      actor_id: "a1",
      phase: "review",
      expires_at: minutesAhead(60),
    });
    server.use(
      listHandler(`*/api/v1/projects/:projectId/tasks`, [task]),
      http.get(`*/api/v1/projects/:projectId/claims`, () =>
        HttpResponse.json(makePage([later, unknown, soon])),
      ),
    );
    renderPanel();

    const group = await screen.findByRole("heading", { name: "In progress (3)" });
    const section = group.closest("section")!;
    const rows = within(section).getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    // Soonest expiry first: c1 (30 min), c3 (60 min), c2 (90 min).
    expect(rows[0]).toHaveTextContent("Claimed task");
    expect(rows[0]).toHaveTextContent(/builder \(agent\) · execution · until /);
    expect(rows[1]).toHaveTextContent("Task 1234abcd");
    expect(rows[1]).toHaveTextContent(/builder \(agent\) · review · until /);
    expect(rows[2]).toHaveTextContent(/builder \(agent\) · planning · until /);
    // The unlisted task's row has no link.
    expect(within(rows[1] as HTMLElement).queryByRole("link")).not.toBeInTheDocument();
    expect(within(rows[0] as HTMLElement).getByRole("link")).toHaveAttribute(
      "href",
      `/projects/${PROJECT_ID}/tasks/t1`,
    );
  });
});

describe("NeedsAttention empty and error states", () => {
  it("shows each group's empty sentence when its list is empty", async () => {
    renderPanel();

    expect(await screen.findByText("No reviews are waiting for you.")).toBeInTheDocument();
    expect(await screen.findByText("Nothing is blocked.")).toBeInTheDocument();
    expect(await screen.findByText("No one is working on a task right now.")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Waiting for you (0)" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Blocked (0)" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "In progress (0)" })).toBeInTheDocument();
  });

  it("keeps the other groups when the claims request fails", async () => {
    server.use(
      http.get(`*/api/v1/projects/:projectId/claims`, () =>
        problemResponse(500, "internal-error", { title: "Claims unavailable" }),
      ),
    );
    renderPanel();

    const group = await screen.findByRole("heading", { name: "In progress (0)" });
    const section = group.closest("section")!;
    expect(await within(section).findByText("Claims unavailable")).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: "Retry" })).toBeInTheDocument();

    expect(await screen.findByText("No reviews are waiting for you.")).toBeInTheDocument();
    expect(await screen.findByText("Nothing is blocked.")).toBeInTheDocument();
  });

  describe("when the pending submissions pass the queue cap", () => {
    // The queue keeps the oldest QUEUE_CAP + 1 here, so the newest is never read.
    function serveSubmissions(firstPolicy: "human" | "agent") {
      const submissions = Array.from({ length: QUEUE_CAP + 1 }, (_, i) =>
        makeSubmission({
          id: `s${i}`,
          kind: "work",
          policy: i === 0 ? firstPolicy : "agent",
          status: "pending",
          task_id: "t2",
          created_at: minutesAgo(5000 - i),
        }),
      );
      const workTask = makeTask({
        id: "t2",
        project_id: PROJECT_ID,
        epic_id: "e1",
        title: "Worked task",
      });
      server.use(
        http.get(`*/api/v1/projects/:projectId/submissions`, () =>
          HttpResponse.json(makePage(submissions)),
        ),
        taskHandler(workTask),
        epicHandler(makeEpic({ id: "e1", project_id: PROJECT_ID, goal_id: "g1" })),
        goalHandler(makeGoal({ id: "g1", project_id: PROJECT_ID })),
      );
    }

    it("does not claim nothing waits", async () => {
      serveSubmissions("agent");
      renderPanel();

      expect(
        await screen.findByRole("heading", { name: "Waiting for you (0+)" }),
      ).toBeInTheDocument();
      expect(
        screen.getByText("None of the oldest 1000 pending submissions is waiting for you."),
      ).toBeInTheDocument();
      expect(screen.queryByText("No reviews are waiting for you.")).not.toBeInTheDocument();
    });

    it("notes the cap under the rows it did find", async () => {
      serveSubmissions("human");
      renderPanel();

      expect(
        await screen.findByRole("heading", { name: "Waiting for you (1+)" }),
      ).toBeInTheDocument();
      expect(
        screen.getByText("Only the oldest 1000 pending submissions were checked."),
      ).toBeInTheDocument();
    });
  });
});
