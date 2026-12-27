import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import {
  makeActor,
  makeDocument,
  makeEpic,
  makeEvent,
  makePage,
  makeProject,
  makeTask,
} from "../../test/fixtures";
import {
  agentListHandler,
  documentListHandler,
  epicListHandler,
  pagedListHandler,
  problemResponse,
  projectHandler,
  sessionHandler,
  taskListHandler,
} from "../../test/msw";
import { renderRoute } from "../../test/test-utils";
import { formatDay, formatTime } from "../../lib/format";

const project = makeProject({ id: "p1", name: "Space Game" });
const owner = makeActor({ id: "o1", kind: "human", label: "Ada" });
const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const TASK = "33333333-3333-4333-8333-333333333333";
const OTHER_TASK = "55555555-5555-4555-8555-555555555555";
const EPIC = "44444444-4444-4444-8444-444444444444";
const DOCUMENT = "66666666-6666-4666-8666-666666666666";
const UNKNOWN = "99999999-9999-4999-8999-999999999999";
const HISTORY = "*/api/v1/projects/:projectId/history";

const engine = makeTask({ id: TASK, project_id: "p1", title: "Fix the engine" });
const cache = makeTask({ id: OTHER_TASK, project_id: "p1", title: "Warm the cache" });
const manual = makeDocument({ id: DOCUMENT, project_id: "p1", title: "Flight manual" });

const base = [sessionHandler({ actor: owner }), projectHandler(project), agentListHandler([agent])];

describe("HistoryScreen", () => {
  it("lists each change with who made it, why, and what it changed", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [
        ...base,
        taskListHandler([engine]),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
            reason: "Waiting on the art pass",
          }),
          makeEvent({
            type: "claim.changed",
            project_id: "p1",
            action: "system.expire",
            actor_id: "a1",
            affected_ids: [TASK],
          }),
          makeEvent({ type: "dependency.changed", project_id: "p1", action: "futureAction" }),
        ]),
      ],
    });

    const region = await screen.findByRole("region", { name: "Changes" });
    const [blocked, expired, unknown] = within(region).getAllByRole("listitem");
    expect(blocked).toHaveTextContent("Task blocked");
    expect(blocked).toHaveTextContent("Ada (you)");
    expect(blocked).toHaveTextContent("Waiting on the art pass");
    expect(within(blocked!).getByRole("link", { name: "Fix the engine" })).toHaveAttribute(
      "href",
      `/projects/p1/tasks/${TASK}`,
    );
    expect(expired).toHaveTextContent("Claim expired");
    expect(expired).toHaveTextContent("Shepherd (automatic)");
    expect(expired).not.toHaveTextContent("builder");
    expect(within(expired!).getByRole("link", { name: "Fix the engine" })).toHaveAttribute(
      "href",
      `/projects/p1/tasks/${TASK}`,
    );
    expect(unknown).toHaveTextContent("futureAction");
    expect(within(unknown!).queryByRole("link")).not.toBeInTheDocument();
  });

  it("names agents by their label", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [
        ...base,
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "claim.changed",
            project_id: "p1",
            action: "claimTask",
            actor_id: "a1",
          }),
        ]),
      ],
    });

    expect(await screen.findByText(/builder \(agent\)/)).toBeInTheDocument();
  });

  it("loads older changes on request", async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 3 }, (_, i) =>
      makeEvent({ type: "goal.changed", project_id: "p1", action: "updateGoal", reason: `r${i}` }),
    );
    renderRoute("/projects/p1/history", {
      handlers: [...base, pagedListHandler(HISTORY, many, 2)],
    });

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getAllByRole("listitem")).toHaveLength(2);
    await user.click(screen.getByRole("button", { name: "Load more" }));
    await waitFor(() =>
      expect(
        within(screen.getByRole("region", { name: "Changes" })).getAllByRole("listitem"),
      ).toHaveLength(3),
    );
  });

  it("says when nothing has happened yet", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [...base, pagedListHandler(HISTORY, [])],
    });

    expect(await screen.findByText("No changes recorded yet.")).toBeInTheDocument();
  });

  it("offers a retry when history cannot load", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [...base, http.get(HISTORY, () => problemResponse(500, "internal"))],
    });

    expect(await screen.findByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("names what changed, links it, and groups rows under day headings", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 23, 12));
    try {
      const todayEvent = makeEvent({
        type: "task.changed",
        project_id: "p1",
        action: "blockTask",
        actor_id: "o1",
        resource_id: TASK,
        reason: "Waiting on the art pass",
        occurred_at: new Date(2026, 11, 23, 11, 59).toISOString(),
      });
      const documentEvent = makeEvent({
        type: "document.changed",
        project_id: "p1",
        action: "createDocument",
        actor_id: "o1",
        resource_id: DOCUMENT,
        occurred_at: new Date(2026, 11, 22, 12).toISOString(),
      });
      const unknownEvent = makeEvent({
        type: "task.changed",
        project_id: "p1",
        action: "updateTask",
        actor_id: "o1",
        resource_id: UNKNOWN,
        occurred_at: new Date(2026, 11, 22, 13).toISOString(),
      });
      const dependencyEvent = makeEvent({
        type: "dependency.changed",
        project_id: "p1",
        action: "createDependency",
        actor_id: "o1",
        affected_ids: [TASK, EPIC],
        occurred_at: new Date(2026, 11, 22, 14).toISOString(),
      });
      const olderEvent = makeEvent({
        type: "task.changed",
        project_id: "p1",
        action: "updateTask",
        actor_id: "o1",
        resource_id: TASK,
        occurred_at: new Date(2026, 11, 20, 10).toISOString(),
      });
      renderRoute("/projects/p1/history", {
        handlers: [
          ...base,
          taskListHandler([engine]),
          epicListHandler([makeEpic({ id: EPIC, project_id: "p1", title: "Flight" })]),
          documentListHandler([manual]),
          pagedListHandler(HISTORY, [
            todayEvent,
            documentEvent,
            unknownEvent,
            dependencyEvent,
            olderEvent,
          ]),
        ],
      });

      const region = await screen.findByRole("region", { name: "Changes" });
      expect(within(region).getByRole("heading", { level: 3, name: "Today" })).toBeInTheDocument();
      expect(
        within(region).getByRole("heading", { level: 3, name: "Yesterday" }),
      ).toBeInTheDocument();
      const olderDay = formatDay(olderEvent.occurred_at, new Date(2026, 11, 23, 12).getTime());
      expect(within(region).getByRole("heading", { level: 3, name: olderDay })).toBeInTheDocument();

      const today = within(region).getByRole("list", { name: "Today" });
      const blocked = within(today).getByRole("listitem");
      expect(blocked).toHaveTextContent("Task blocked");
      expect(within(blocked).getByRole("link", { name: "Fix the engine" })).toHaveAttribute(
        "href",
        `/projects/p1/tasks/${TASK}`,
      );
      // The meta line carries the time only; the day heading carries the date.
      expect(blocked).toHaveTextContent(formatTime(todayEvent.occurred_at));
      expect(blocked).not.toHaveTextContent("2026");

      const rows = within(within(region).getByRole("list", { name: "Yesterday" })).getAllByRole(
        "listitem",
      );
      expect(within(rows[0]!).getByRole("link", { name: "Flight manual" })).toHaveAttribute(
        "href",
        `/projects/p1/documents/${DOCUMENT}`,
      );
      // An id in no list falls back to the "Open <kind>" link.
      expect(within(rows[1]!).getByRole("link", { name: "Open task" })).toHaveAttribute(
        "href",
        `/projects/p1/tasks/${UNKNOWN}`,
      );
      // A dependency names both sides as plain text, with no link.
      expect(rows[2]).toHaveTextContent("Fix the engine needs Flight");
      expect(within(rows[2]!).queryByRole("link")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("HistoryScreen filters", () => {
  it("choosing Show → Reviews sets ?kind=reviews and hides task rows", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/history", {
      handlers: [
        ...base,
        taskListHandler([engine, cache]),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
          }),
          makeEvent({
            type: "submission.changed",
            project_id: "p1",
            action: "reviewSubmission",
            actor_id: "a1",
            affected_ids: [OTHER_TASK],
          }),
        ]),
      ],
    });

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getByText("Task blocked")).toBeInTheDocument();
    expect(within(region).getByText("Submission reviewed")).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText("Show"), "reviews");

    await waitFor(() => expect(router.state.location.search).toBe("?kind=reviews"));
    const filtered = screen.getByRole("region", { name: "Changes" });
    expect(within(filtered).queryByText("Task blocked")).not.toBeInTheDocument();
    expect(within(filtered).getByText("Submission reviewed")).toBeInTheDocument();
    expect(within(filtered).getByText("1 of 2 loaded changes")).toBeInTheDocument();
    // The submission's subject links to its task, beside the "Open submission" link.
    const row = within(filtered).getByText("Submission reviewed").closest("li")!;
    expect(within(row).getByRole("link", { name: "Warm the cache" })).toHaveAttribute(
      "href",
      `/projects/p1/tasks/${OTHER_TASK}`,
    );
    expect(within(row).getByRole("link", { name: "Open submission" })).toBeInTheDocument();
  });

  it("By → Shepherd sets ?by=system and keeps only system actions", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/history", {
      handlers: [
        ...base,
        taskListHandler([engine]),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "claim.changed",
            project_id: "p1",
            action: "system.expire",
            actor_id: "a1",
            affected_ids: [TASK],
          }),
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
          }),
        ]),
      ],
    });

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getAllByRole("listitem")).toHaveLength(2);

    await user.click(
      within(screen.getByRole("group", { name: "By" })).getByRole("button", { name: "Shepherd" }),
    );

    await waitFor(() => expect(router.state.location.search).toBe("?by=system"));
    const filtered = screen.getByRole("region", { name: "Changes" });
    expect(within(filtered).getByText("Claim expired")).toBeInTheDocument();
    expect(within(filtered).queryByText("Task blocked")).not.toBeInTheDocument();
    expect(within(filtered).getByText("1 of 2 loaded changes")).toBeInTheDocument();
  });

  it("opening ?kind=documents filters on first render", async () => {
    renderRoute("/projects/p1/history?kind=documents", {
      handlers: [
        ...base,
        taskListHandler([engine]),
        documentListHandler([manual]),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "document.changed",
            project_id: "p1",
            action: "createDocument",
            actor_id: "o1",
            resource_id: DOCUMENT,
          }),
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
          }),
        ]),
      ],
    });

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getByText("Document created")).toBeInTheDocument();
    expect(within(region).getByRole("link", { name: "Flight manual" })).toHaveAttribute(
      "href",
      `/projects/p1/documents/${DOCUMENT}`,
    );
    expect(within(region).queryByText("Task blocked")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Show")).toHaveValue("documents");
  });

  it("loads older pages until a match when nothing loaded matches", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/history?kind=reviews", {
      handlers: [
        ...base,
        taskListHandler([engine, cache]),
        pagedListHandler(
          HISTORY,
          [
            makeEvent({
              type: "task.changed",
              project_id: "p1",
              action: "blockTask",
              actor_id: "o1",
              resource_id: TASK,
            }),
            makeEvent({
              type: "task.changed",
              project_id: "p1",
              action: "updateTask",
              actor_id: "o1",
              resource_id: TASK,
            }),
            makeEvent({
              type: "submission.changed",
              project_id: "p1",
              action: "reviewSubmission",
              actor_id: "a1",
              affected_ids: [OTHER_TASK],
            }),
          ],
          2,
        ),
      ],
    });

    expect(
      await screen.findByText("No loaded change matches. Load older changes to look further back."),
    ).toBeInTheDocument();
    expect(screen.getByText("0 of 2 loaded changes")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Load more" }));

    expect(await screen.findByText("Submission reviewed")).toBeInTheDocument();
    expect(screen.getByText("1 of 3 loaded changes")).toBeInTheDocument();
    expect(
      screen.queryByText("No loaded change matches. Load older changes to look further back."),
    ).not.toBeInTheDocument();
  });

  it("clears both params when nothing matches and no page is left", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/history?kind=reviews&by=system", {
      handlers: [
        ...base,
        taskListHandler([engine]),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
          }),
        ]),
      ],
    });

    expect(await screen.findByText("No change matches these filters.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));

    await waitFor(() => expect(router.state.location.search).toBe(""));
    expect(await screen.findByText("Task blocked")).toBeInTheDocument();
  });

  it("by=you keeps the owner's rows and by=agents keeps agent rows", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/history?by=you", {
      handlers: [
        ...base,
        taskListHandler([engine, cache]),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
          }),
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "updateTask",
            actor_id: "a1",
            resource_id: OTHER_TASK,
          }),
        ]),
      ],
    });

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getByText("Task blocked")).toBeInTheDocument();
    expect(within(region).queryByText("Task edited")).not.toBeInTheDocument();

    await user.click(
      within(screen.getByRole("group", { name: "By" })).getByRole("button", { name: "Agents" }),
    );

    await waitFor(() => expect(router.state.location.search).toBe("?by=agents"));
    const filtered = screen.getByRole("region", { name: "Changes" });
    expect(within(filtered).queryByText("Task blocked")).not.toBeInTheDocument();
    expect(within(filtered).getByText("Task edited")).toBeInTheDocument();
  });

  it("shows a loading state in place of the list while the agents list is in flight", async () => {
    const user = userEvent.setup();
    let releaseAgents!: () => void;
    const agentsReady = new Promise<void>((resolve) => {
      releaseAgents = resolve;
    });
    let historyAnswered = false;
    const { router } = renderRoute("/projects/p1/history", {
      handlers: [
        sessionHandler({ actor: owner }),
        projectHandler(project),
        http.get("*/api/v1/agents", async () => {
          await agentsReady;
          return HttpResponse.json(makePage([agent]));
        }),
        http.get(HISTORY, () => {
          historyAnswered = true;
          return HttpResponse.json(
            makePage([
              makeEvent({
                type: "task.changed",
                project_id: "p1",
                action: "blockTask",
                actor_id: "a1",
                resource_id: TASK,
              }),
            ]),
          );
        }),
      ],
    });

    // The unfiltered list loads while the agents list is still in flight.
    await waitFor(() => expect(historyAnswered).toBe(true));
    expect(await screen.findByText("Task blocked")).toBeInTheDocument();

    // Choosing By → Agents must hold the loaded list back until the agents list arrives.
    const agentsButton = within(screen.getByRole("group", { name: "By" })).getByRole("button", {
      name: "Agents",
    });
    await user.click(agentsButton);
    await waitFor(() => expect(router.state.location.search).toBe("?by=agents"));
    // The render that presses "Agents" also swaps the list area.
    await waitFor(() => expect(agentsButton).toHaveAttribute("aria-pressed", "true"));
    expect(screen.queryByRole("region", { name: "Changes" })).not.toBeInTheDocument();
    expect(screen.getAllByText("Loading…").length).toBeGreaterThan(0);
    expect(screen.queryByText("No change matches these filters.")).not.toBeInTheDocument();

    releaseAgents();
    expect(await screen.findByText("Task blocked")).toBeInTheDocument();
    expect(screen.getByText("1 of 1 loaded changes")).toBeInTheDocument();
  });

  it("offers a retry when the agents list fails with by=agents", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/history?by=agents", {
      handlers: [
        sessionHandler({ actor: owner }),
        projectHandler(project),
        http.get("*/api/v1/agents", () => problemResponse(500, "internal")),
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            action: "blockTask",
            actor_id: "o1",
            resource_id: TASK,
          }),
        ]),
      ],
    });

    const retry = await screen.findByRole("button", { name: "Retry" });
    expect(screen.queryByRole("region", { name: "Changes" })).not.toBeInTheDocument();
    // The retry refetches the agents list, which keeps failing.
    await user.click(retry);
    expect(await screen.findByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});
