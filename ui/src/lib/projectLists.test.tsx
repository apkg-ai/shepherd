import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { makePage, makeTask } from "../test/fixtures";
import { server } from "../test/msw";
import { useAllTasks } from "./projectLists";
import { useTaskList } from "../screens/tasks/list/useTaskList";

describe("projectLists", () => {
  it("useAllTasks and useTaskList share one task-list request", async () => {
    let taskReads = 0;
    server.use(
      http.get("*/api/v1/projects/:projectId/tasks", () => {
        taskReads++;
        return HttpResponse.json(makePage([makeTask({ id: "t1", project_id: "p1" })]));
      }),
      http.get("*/api/v1/projects/:projectId/goals", () => HttpResponse.json(makePage([]))),
      http.get("*/api/v1/projects/:projectId/task-types", () => HttpResponse.json(makePage([]))),
    );
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 } },
    });

    function Probe() {
      const all = useAllTasks("p1");
      const list = useTaskList("p1");
      return (
        <div>
          <span data-testid="all">{all.data?.length ?? "pending"}</span>
          <span data-testid="list">{list.status}</span>
        </div>
      );
    }

    render(
      <QueryClientProvider client={queryClient}>
        <Probe />
      </QueryClientProvider>,
    );

    await waitFor(() => expect(screen.getByTestId("list")).toHaveTextContent("ready"));
    expect(screen.getByTestId("all")).toHaveTextContent("1");
    expect(taskReads).toBe(1);
  });
});
