import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router";
import { HistoryList } from "./HistoryList";
import { makeEvent, makePage, makeTask } from "../../test/fixtures";
import { agentListHandler, pagedListHandler, server, sessionHandler } from "../../test/msw";
import { formatTime } from "../../lib/format";

const HISTORY = "*/api/v1/projects/:projectId/history";
const TASK = "33333333-3333-4333-8333-333333333333";
const EPIC = "44444444-4444-4444-8444-444444444444";

function renderList(
  path: string,
  events: ReturnType<typeof makeEvent>[],
  options: { resourceId?: string; headingLevel?: 3 | 4 } = {},
) {
  server.use(sessionHandler(), agentListHandler(), pagedListHandler(HISTORY, events));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <HistoryList
          projectId="p1"
          resourceId={options.resourceId}
          headingLevel={options.headingLevel ?? 4}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("HistoryList", () => {
  it("links an event's target except the page you are on", async () => {
    renderList(
      `/projects/p1/tasks/${TASK}`,
      [
        makeEvent({ type: "task.changed", project_id: "p1", resource_id: TASK }),
        makeEvent({ type: "epic.changed", project_id: "p1", resource_id: EPIC }),
      ],
      { resourceId: TASK },
    );

    const region = await screen.findByRole("region", { name: "Changes" });
    const [own, other] = within(region).getAllByRole("listitem");
    expect(within(own!).queryByRole("link")).not.toBeInTheDocument();
    expect(within(other!).getByRole("link", { name: "Open epic" })).toHaveAttribute(
      "href",
      `/projects/p1/epics/${EPIC}`,
    );
  });

  it("keeps every link on the project history screen", async () => {
    renderList(
      "/projects/p1/history",
      [makeEvent({ type: "task.changed", project_id: "p1", resource_id: TASK })],
      { headingLevel: 3 },
    );

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getByRole("link", { name: "Open task" })).toHaveAttribute(
      "href",
      `/projects/p1/tasks/${TASK}`,
    );
  });

  it("groups a timeline's rows under a day heading and shows the time only", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 23, 12));
    try {
      const occurredAt = new Date(2026, 11, 23, 11, 59).toISOString();
      renderList(
        `/projects/p1/tasks/${TASK}`,
        [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            resource_id: TASK,
            actor_id: "o1",
            occurred_at: occurredAt,
          }),
        ],
        { resourceId: TASK },
      );

      const region = await screen.findByRole("region", { name: "Changes" });
      expect(within(region).getByRole("heading", { level: 4, name: "Today" })).toBeInTheDocument();
      const item = within(region).getByRole("listitem");
      expect(item).toHaveTextContent(formatTime(occurredAt));
      expect(item).not.toHaveTextContent("2026");
    } finally {
      vi.useRealTimers();
    }
  });

  it("relabels the day headings at local midnight without another update", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    vi.setSystemTime(new Date(2026, 11, 23, 23, 59, 30));
    try {
      renderList(
        `/projects/p1/tasks/${TASK}`,
        [
          makeEvent({
            type: "task.changed",
            project_id: "p1",
            resource_id: TASK,
            occurred_at: new Date(2026, 11, 23, 23).toISOString(),
          }),
        ],
        { resourceId: TASK },
      );

      const region = await screen.findByRole("region", { name: "Changes" });
      expect(within(region).getByRole("heading", { level: 4, name: "Today" })).toBeInTheDocument();
      act(() => vi.advanceTimersByTime(60_000));
      expect(
        within(region).getByRole("heading", { level: 4, name: "Yesterday" }),
      ).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("requests no project lists and shows no subject titles in timeline mode", async () => {
    const listRequests: string[] = [];
    server.use(
      http.get("*/api/v1/projects/:projectId/tasks", () => {
        listRequests.push("tasks");
        return HttpResponse.json(
          makePage([makeTask({ id: TASK, project_id: "p1", title: "Fix the engine" })]),
        );
      }),
      ...["epics", "goals", "task-types", "documents"].map((name) =>
        http.get(`*/api/v1/projects/:projectId/${name}`, () => {
          listRequests.push(name);
          return HttpResponse.json(makePage([]));
        }),
      ),
    );
    renderList(
      `/projects/p1/tasks/${TASK}`,
      [makeEvent({ type: "task.changed", project_id: "p1", resource_id: TASK })],
      { resourceId: TASK },
    );

    const region = await screen.findByRole("region", { name: "Changes" });
    expect(within(region).getByRole("listitem")).not.toHaveTextContent("Fix the engine");
    expect(listRequests).toEqual([]);
  });
});
