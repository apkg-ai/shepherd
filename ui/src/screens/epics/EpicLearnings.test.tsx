import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router";
import { http, HttpResponse } from "msw";
import { problemResponse, server, sessionHandler } from "../../test/msw";
import { makeLearning, makePage } from "../../test/fixtures";
import { createQueryClient } from "../../lib/queryClient";
import { EpicLearnings } from "./EpicLearnings";
import "../../i18n";

const learningsPath = "*/api/v1/projects/:projectId/epics/:epicId/learnings";

function renderLearnings({
  memory = true,
  taskTitles = new Map<string, string>(),
}: { memory?: boolean; taskTitles?: ReadonlyMap<string, string> } = {}) {
  const client = createQueryClient({ onMutationError: () => {} });
  client.setDefaultOptions({ queries: { retry: false, gcTime: 0 } });
  server.use(sessionHandler());
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <EpicLearnings projectId="p1" epicId="e1" memory={memory} taskTitles={taskTitles} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return screen.getByRole("region", { name: "Epic learnings" });
}

describe("EpicLearnings", () => {
  it("lists learnings in served order, linking each to its task", async () => {
    server.use(
      http.get(learningsPath, () =>
        HttpResponse.json(
          makePage([
            makeLearning({ session_id: "s1", task_id: "t1", body: "First learning" }),
            makeLearning({ session_id: "s2", task_id: "t2", body: "Second learning" }),
          ]),
        ),
      ),
    );
    const region = renderLearnings({ taskTitles: new Map([["t1", "Known task"]]) });

    const items = await within(region).findAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("First learning");
    expect(items[1]).toHaveTextContent("Second learning");
    expect(within(items[0]!).getByRole("link", { name: "Known task" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t1",
    );
    expect(within(items[1]!).getByRole("link", { name: "Open task" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t2",
    );
  });

  it("shows the empty state", async () => {
    const region = renderLearnings();
    expect(await within(region).findByText(/No accepted learnings yet/)).toBeInTheDocument();
  });

  it("notes when memory is off", async () => {
    const region = renderLearnings({ memory: false });
    expect(
      await within(region).findByText(/Memory is off for this project, so tasks do not receive/),
    ).toBeInTheDocument();
  });

  it("load more fetches the next cursor", async () => {
    const user = userEvent.setup();
    const cursors: Array<string | null> = [];
    server.use(
      http.get(learningsPath, ({ request }) => {
        const cursor = new URL(request.url).searchParams.get("cursor");
        cursors.push(cursor);
        return cursor
          ? HttpResponse.json(makePage([makeLearning({ session_id: "s2", body: "Second" })]))
          : HttpResponse.json(
              makePage([makeLearning({ session_id: "s1", body: "First" })], "next"),
            );
      }),
    );
    const region = renderLearnings();

    await within(region).findByText("First");
    await user.click(within(region).getByRole("button", { name: "Load more" }));

    expect(await within(region).findByText("Second")).toBeInTheDocument();
    expect(cursors).toEqual([null, "next"]);
  });

  it("shows the error state on a 500 and retries", async () => {
    const user = userEvent.setup();
    let reads = 0;
    server.use(
      http.get(learningsPath, () =>
        ++reads === 1
          ? problemResponse(500, "internal", { title: "Learnings unavailable" })
          : HttpResponse.json(makePage([makeLearning({ body: "Recovered" })])),
      ),
    );
    const region = renderLearnings();

    expect(await within(region).findByRole("alert")).toHaveTextContent("Learnings unavailable");
    await user.click(within(region).getByRole("button", { name: "Retry" }));
    expect(await within(region).findByText("Recovered")).toBeInTheDocument();
  });
});
