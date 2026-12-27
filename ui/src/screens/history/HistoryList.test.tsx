import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MemoryRouter } from "react-router";
import { HistoryList } from "./HistoryList";
import { makeEvent } from "../../test/fixtures";
import { agentListHandler, pagedListHandler, server, sessionHandler } from "../../test/msw";

const HISTORY = "*/api/v1/projects/:projectId/history";
const TASK = "33333333-3333-4333-8333-333333333333";
const EPIC = "44444444-4444-4444-8444-444444444444";

function renderList(path: string, events: ReturnType<typeof makeEvent>[], resourceId?: string) {
  server.use(sessionHandler(), agentListHandler(), pagedListHandler(HISTORY, events));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <HistoryList projectId="p1" resourceId={resourceId} />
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
      TASK,
    );

    const list = await screen.findByRole("list", { name: "Changes" });
    const [own, other] = within(list).getAllByRole("listitem");
    expect(within(own!).queryByRole("link")).not.toBeInTheDocument();
    expect(within(other!).getByRole("link", { name: "Open epic" })).toHaveAttribute(
      "href",
      `/projects/p1/epics/${EPIC}`,
    );
  });

  it("keeps every link on the project history screen", async () => {
    renderList("/projects/p1/history", [
      makeEvent({ type: "task.changed", project_id: "p1", resource_id: TASK }),
    ]);

    const list = await screen.findByRole("list", { name: "Changes" });
    expect(within(list).getByRole("link", { name: "Open task" })).toHaveAttribute(
      "href",
      `/projects/p1/tasks/${TASK}`,
    );
  });
});
