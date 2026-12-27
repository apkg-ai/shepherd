import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse, type RequestHandler } from "msw";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { invalidateForEvents } from "../api/invalidate";
import {
  makeEpic,
  makeEvent,
  makePage,
  makeProject,
  makeSubmission,
  makeTask,
} from "../test/fixtures";
import { server } from "../test/msw";
import { ProjectSidebar } from "./ProjectSidebar";

const project = makeProject({ id: "p1", name: "Space Game" });

function renderSidebar(pathname = "/projects/p1", handlers: RequestHandler[] = []) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0, refetchOnWindowFocus: false } },
  });
  server.use(...handlers);
  render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter initialEntries={[pathname]}>
        <ProjectSidebar project={project} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { queryClient };
}

/** Every count query has answered, so the badge reflects the served counts. */
async function countsSettled(queryClient: QueryClient) {
  await waitFor(() => {
    const queries = queryClient.getQueryCache().getAll();
    expect(queries.length).toBe(3);
    expect(queries.every((query) => query.state.status === "success")).toBe(true);
  });
}

describe("ProjectSidebar", () => {
  it("renders the Project navigation with a link to every section", async () => {
    renderSidebar();

    const nav = await screen.findByRole("navigation", { name: "Project" });
    expect(within(nav).getByRole("link", { name: "Overview" })).toHaveAttribute(
      "href",
      "/projects/p1",
    );
    expect(within(nav).getByRole("link", { name: "Tasks" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks",
    );
    expect(within(nav).getByRole("link", { name: "Review" })).toHaveAttribute(
      "href",
      "/projects/p1/review",
    );
    expect(within(nav).getByRole("link", { name: "Knowledge" })).toHaveAttribute(
      "href",
      "/projects/p1/knowledge",
    );
    expect(within(nav).getByRole("link", { name: "History" })).toHaveAttribute(
      "href",
      "/projects/p1/history",
    );
    expect(within(nav).getByRole("link", { name: "Settings" })).toHaveAttribute(
      "href",
      "/projects/p1/settings",
    );
  });

  it("marks only the exact route as the current page", async () => {
    renderSidebar("/projects/p1/review");

    const nav = await screen.findByRole("navigation", { name: "Project" });
    expect(within(nav).getByRole("link", { name: "Review" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(within(nav).getByRole("link", { name: "Overview" })).not.toHaveAttribute("aria-current");
  });

  it("marks Overview current on the project index", async () => {
    renderSidebar("/projects/p1");

    const nav = await screen.findByRole("navigation", { name: "Project" });
    expect(within(nav).getByRole("link", { name: "Overview" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(within(nav).getByRole("link", { name: "Review" })).not.toHaveAttribute("aria-current");
  });

  it("marks Tasks current on the task list", async () => {
    renderSidebar("/projects/p1/tasks");

    const nav = await screen.findByRole("navigation", { name: "Project" });
    expect(within(nav).getByRole("link", { name: "Tasks" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("highlights Tasks without aria-current on a task detail page", async () => {
    renderSidebar("/projects/p1/tasks/t1");

    const nav = await screen.findByRole("navigation", { name: "Project" });
    const tasks = within(nav).getByRole("link", { name: "Tasks" });
    expect(tasks).toHaveAttribute("data-active", "true");
    expect(tasks).not.toHaveAttribute("aria-current");
    const overview = within(nav).getByRole("link", { name: "Overview" });
    expect(overview).not.toHaveAttribute("data-active");
    expect(overview).not.toHaveAttribute("aria-current");
  });

  it("shows the project name as plain text, with the archived badge when archived", () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <MemoryRouter>
          <ProjectSidebar project={{ ...project, archived: true }} />
        </MemoryRouter>
      </QueryClientProvider>,
    );

    const name = screen.getByText("Space Game");
    expect(name.tagName).toBe("P");
    expect(name).toHaveAttribute("title", "Space Game");
    expect(screen.getByText("Archived")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Space Game" })).not.toBeInTheDocument();
  });

  it("folds the navigation into a menu button that a link click closes", async () => {
    const user = userEvent.setup();
    renderSidebar();

    const button = screen.getByRole("button", { name: "Project menu" });
    expect(button).toHaveAttribute("aria-expanded", "false");
    const list = document.getElementById(button.getAttribute("aria-controls")!);
    expect(list).toHaveAttribute("data-open", "false");

    await user.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(list).toHaveAttribute("data-open", "true");

    const nav = screen.getByRole("navigation", { name: "Project" });
    await user.click(within(nav).getByRole("link", { name: "History" }));
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(list).toHaveAttribute("data-open", "false");
    expect(button).toHaveFocus();
  });

  it("closes the menu when the link to the current page is clicked", async () => {
    const user = userEvent.setup();
    renderSidebar("/projects/p1/history");

    const button = screen.getByRole("button", { name: "Project menu" });
    await user.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");

    const nav = screen.getByRole("navigation", { name: "Project" });
    await user.click(within(nav).getByRole("link", { name: "History" }));
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(button).toHaveFocus();
  });
});

describe("review count", () => {
  it("counts proposed epics, proposed tasks and pending human submissions", async () => {
    const seen: string[] = [];
    renderSidebar("/projects/p1", [
      http.get("*/api/v1/projects/:projectId/epics", ({ request }) => {
        const params = new URL(request.url).searchParams;
        seen.push(`epics status=${params.get("status")}`);
        const items = [makeEpic({ id: "e1", project_id: "p1", status: "proposed" })];
        if (params.get("status") !== "proposed") {
          items.push(makeEpic({ id: "e2", project_id: "p1", status: "open" }));
        }
        return HttpResponse.json(makePage(items));
      }),
      http.get("*/api/v1/projects/:projectId/tasks", ({ request }) => {
        const params = new URL(request.url).searchParams;
        seen.push(`tasks status=${params.get("status")}`);
        const items = [makeTask({ id: "t1", project_id: "p1", status: "proposed" })];
        if (params.get("status") !== "proposed") {
          items.push(makeTask({ id: "t2", project_id: "p1", status: "open" }));
        }
        return HttpResponse.json(makePage(items));
      }),
      http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
        const params = new URL(request.url).searchParams;
        seen.push(`submissions status=${params.get("status")} policy=${params.get("policy")}`);
        const items = [
          makeSubmission({ id: "s1", status: "pending", policy: "human" }),
          makeSubmission({ id: "s2", status: "pending", policy: "human" }),
        ];
        if (params.get("policy") !== "human") {
          items.push(makeSubmission({ id: "s3", status: "pending", policy: "agent" }));
        }
        if (params.get("status") !== "pending") {
          items.push(makeSubmission({ id: "s4", status: "accepted", policy: "human" }));
        }
        return HttpResponse.json(makePage(items));
      }),
    ]);

    const nav = await screen.findByRole("navigation", { name: "Project" });
    expect(
      await within(nav).findByRole("link", { name: "Review, 4 waiting for you" }),
    ).toBeInTheDocument();
    expect(seen).toContain("epics status=proposed");
    expect(seen).toContain("tasks status=proposed");
    expect(seen).toContain("submissions status=pending policy=human");
  });

  it("shows no badge when nothing waits for the owner", async () => {
    const { queryClient } = renderSidebar();

    const nav = await screen.findByRole("navigation", { name: "Project" });
    await countsSettled(queryClient);
    expect(within(nav).getByRole("link", { name: "Review" })).toHaveTextContent(/^Review$/);
  });

  it("caps the count at 100 without requesting further pages", async () => {
    let pages = 0;
    renderSidebar("/projects/p1", [
      http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
        const params = new URL(request.url).searchParams;
        pages++;
        const limit = Number(params.get("limit") ?? 50);
        const start = Number(params.get("cursor") ?? 0);
        const items = Array.from({ length: Math.min(limit, 250 - start) }, (_, i) =>
          makeSubmission({ id: `s${start + i}`, status: "pending", policy: "human" }),
        );
        const next = start + items.length;
        return HttpResponse.json(makePage(items, next < 250 ? String(next) : undefined));
      }),
    ]);

    const nav = await screen.findByRole("navigation", { name: "Project" });
    const review = await within(nav).findByRole("link", {
      name: "Review, more than 99 waiting for you",
    });
    expect(within(review).getByText("99+")).toBeInTheDocument();
    expect(pages).toBe(1);
  });

  it("updates the badge when a change event invalidates the count", async () => {
    let pending = 0;
    const { queryClient } = renderSidebar("/projects/p1", [
      http.get("*/api/v1/projects/:projectId/submissions", () =>
        HttpResponse.json(
          makePage(
            Array.from({ length: pending }, (_, i) =>
              makeSubmission({ id: `s${i}`, status: "pending", policy: "human" }),
            ),
          ),
        ),
      ),
    ]);

    const nav = await screen.findByRole("navigation", { name: "Project" });
    await countsSettled(queryClient);
    expect(within(nav).getByRole("link", { name: "Review" })).toBeInTheDocument();

    pending = 2;
    await act(() =>
      invalidateForEvents(queryClient, "p1", [
        makeEvent({
          type: "submission.changed",
          project_id: "p1",
          resource_id: "s0",
          affected_ids: ["t1"],
        }),
      ]),
    );

    expect(
      await within(nav).findByRole("link", { name: "Review, 2 waiting for you" }),
    ).toBeInTheDocument();
  });
});
