import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { FakeEventSource } from "../test/fakeEventSource";
import { makeEvent, makeProject } from "../test/fixtures";
import { sessionHandler, projectHandler, goalListHandler, problemResponse } from "../test/msw";
import { renderRoute } from "../test/test-utils";
import { http, HttpResponse } from "msw";

const project = makeProject({ id: "p1", name: "Space Game" });

describe("AppLayout", () => {
  it("renders child content inside the layout", async () => {
    renderRoute("/projects/p1", {
      handlers: [sessionHandler(), projectHandler(project), goalListHandler([])],
    });

    expect(await screen.findByRole("heading", { name: "Space Game" })).toBeInTheDocument();
  });

  it("shows error state when project fails to load", async () => {
    renderRoute("/projects/p1", {
      handlers: [
        sessionHandler(),
        http.get("/api/v1/projects/p1", () =>
          problemResponse(500, "internal-error", { title: "Server Error" }),
        ),
        goalListHandler([]),
      ],
    });

    expect(await screen.findByText("Server Error")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("shows loading state while project loads", async () => {
    renderRoute("/projects/p1", {
      handlers: [sessionHandler(), projectHandler(project), goalListHandler([])],
    });

    expect(screen.getByText("Loading…")).toBeInTheDocument();
  });

  it("loads the page only once the change feed is open", async () => {
    FakeEventSource.autoOpen = false;
    let goalReads = 0;
    renderRoute("/projects/p1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        http.get("/api/v1/projects/:projectId/goals", () => {
          goalReads++;
          return HttpResponse.json({ items: [] });
        }),
      ],
    });
    await waitFor(() => expect(FakeEventSource.instances).toHaveLength(1));
    expect(FakeEventSource.latest().url).toBe("/api/v1/projects/p1/events");
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(screen.getByText("Loading…")).toBeInTheDocument();
    expect(goalReads).toBe(0);

    act(() => FakeEventSource.latest().open());

    expect(await screen.findByRole("heading", { name: "Space Game" })).toBeInTheDocument();
    expect(goalReads).toBe(1);
  });

  it("renders the page when the feed fails before opening", async () => {
    FakeEventSource.autoOpen = false;
    renderRoute("/projects/p1", {
      handlers: [sessionHandler(), projectHandler(project), goalListHandler([])],
    });
    await waitFor(() => expect(FakeEventSource.instances).toHaveLength(1));

    act(() => FakeEventSource.latest().fail());

    expect(await screen.findByRole("heading", { name: "Space Game" })).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Reconnecting…");
  });

  it("keeps the page under a reconnecting notice while the feed is down", async () => {
    renderRoute("/projects/p1", {
      handlers: [sessionHandler(), projectHandler(project), goalListHandler([])],
    });
    await screen.findByRole("heading", { name: "Space Game" });

    act(() => FakeEventSource.latest().fail());

    expect(screen.getByRole("status")).toHaveTextContent("Reconnecting…");
    expect(screen.getByRole("heading", { name: "Space Game" })).toBeInTheDocument();
    // The next attempt opens and the notice goes.
    await waitFor(() => expect(screen.queryByText(/Reconnecting/)).not.toBeInTheDocument());
    expect(FakeEventSource.latest().url).toBe("/api/v1/projects/p1/events");
  });

  it("keeps the page when a live refresh of the project fails", async () => {
    const live = makeProject({ id: crypto.randomUUID(), name: "Live Game" });
    let reads = 0;
    renderRoute(`/projects/${live.id}`, {
      handlers: [
        sessionHandler(),
        http.get(`/api/v1/projects/${live.id}`, () =>
          ++reads > 1
            ? problemResponse(500, "internal", { title: "Refresh failed" })
            : HttpResponse.json(live),
        ),
        goalListHandler([]),
      ],
    });
    await screen.findByRole("heading", { name: "Live Game" });

    act(() =>
      FakeEventSource.latest().change(
        makeEvent({ type: "project.changed", project_id: live.id, resource_id: live.id }),
      ),
    );

    await waitFor(() => expect(reads).toBe(2));
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(screen.getByRole("heading", { name: "Live Game" })).toBeInTheDocument();
    expect(screen.queryByText("Refresh failed")).not.toBeInTheDocument();
  });
});
