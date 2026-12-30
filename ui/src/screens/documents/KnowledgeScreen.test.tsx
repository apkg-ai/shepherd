import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  documentListHandler,
  problemResponse,
  projectHandler,
  sessionHandler,
} from "../../test/msw";
import { makeDocument, makePage, makeProject } from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const brief = makeDocument({
  id: "d1",
  project_id: "p1",
  owner_kind: "project",
  owner_id: "p1",
  kind: "brief",
  title: "Product brief",
  revision: 3,
});
const decision = makeDocument({
  id: "d2",
  project_id: "p1",
  owner_kind: "project",
  owner_id: "p1",
  kind: "decision",
  title: "Use SQLite",
});
const taskNote = makeDocument({ id: "d3", owner_kind: "task", owner_id: "t1", title: "Task note" });

const handlers = [
  sessionHandler(),
  projectHandler(project),
  documentListHandler([brief, decision, taskNote]),
];

describe("KnowledgeScreen", () => {
  it("lists project documents with their kind and revision", async () => {
    renderRoute("/projects/p1/knowledge", { handlers });

    expect(await screen.findByRole("heading", { name: "Knowledge", level: 2 })).toBeVisible();
    expect(await screen.findByRole("link", { name: /Product brief/ })).toHaveAttribute(
      "href",
      "/projects/p1/documents/d1",
    );
    expect(screen.getByRole("link", { name: /Use SQLite/ })).toBeInTheDocument();
    expect(screen.queryByText("Task note")).not.toBeInTheDocument();
    expect(screen.getByText(/Revision 3 · updated/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "New document" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/new?owner_kind=project&owner_id=p1",
    );
  });

  it("filters by kind through the URL and carries the kind to new documents", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/knowledge", { handlers });

    await user.click(await screen.findByRole("button", { name: "Decision" }));

    expect(router.state.location.search).toBe("?kind=decision");
    await waitFor(() =>
      expect(screen.queryByRole("link", { name: /Product brief/ })).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("link", { name: /Use SQLite/ })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "New document" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/new?owner_kind=project&owner_id=p1&kind=decision",
    );

    await user.click(screen.getByRole("button", { name: "All kinds" }));
    expect(router.state.location.search).toBe("");
  });

  it("ignores an unknown kind in the URL", async () => {
    renderRoute("/projects/p1/knowledge?kind=bogus", { handlers });

    expect(await screen.findByRole("link", { name: /Product brief/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "All kinds" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("shows a chip for every kind plus All kinds", async () => {
    renderRoute("/projects/p1/knowledge", { handlers });

    for (const name of ["All kinds", "Brief", "Plan", "Finding", "Handoff", "Note", "Decision"]) {
      expect(await screen.findByRole("button", { name })).toBeInTheDocument();
    }
  });

  it("sends the selected kind to the documents request", async () => {
    const user = userEvent.setup();
    const kinds: Array<string | null> = [];
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents", ({ request }) => {
          const params = new URL(request.url).searchParams;
          // The memory panel's own query is not the DocumentsSection request.
          if (params.get("kind") === "memory") return HttpResponse.json(makePage([]));
          kinds.push(params.get("kind"));
          const matches = [brief, decision, taskNote].filter(
            (document) =>
              (!params.get("owner_kind") || document.owner_kind === params.get("owner_kind")) &&
              (!params.get("owner_id") || document.owner_id === params.get("owner_id")) &&
              (!params.get("kind") || document.kind === params.get("kind")),
          );
          return HttpResponse.json(makePage(matches));
        }),
        ...handlers,
      ],
    });

    await screen.findByRole("link", { name: /Product brief/ });
    await user.click(screen.getByRole("button", { name: "Decision" }));

    await waitFor(() => expect(kinds).toContain("decision"));
  });

  it("presses the kind carried in the URL on load", async () => {
    renderRoute("/projects/p1/knowledge?kind=note", { handlers });

    expect(await screen.findByRole("button", { name: "Note" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("shows an empty state", async () => {
    renderRoute("/projects/p1/knowledge", {
      handlers: [documentListHandler([]), ...handlers],
    });

    expect(await screen.findByText("No documents yet.")).toBeInTheDocument();
  });

  it("pages through long lists", async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 3 }, (_, i) =>
      makeDocument({ id: `k${i}`, owner_kind: "project", owner_id: "p1", title: `Doc ${i}` }),
    );
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents", ({ request }) => {
          const params = new URL(request.url).searchParams;
          if (params.get("kind") === "memory") return HttpResponse.json(makePage([]));
          const start = Number(params.get("cursor") ?? 0);
          const end = start + Math.min(Number(params.get("limit") ?? 50), 2);
          return HttpResponse.json(
            makePage(many.slice(start, end), end < many.length ? String(end) : undefined),
          );
        }),
        ...handlers,
      ],
    });

    expect(await screen.findByRole("link", { name: /Doc 1/ })).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /Doc 2/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByRole("link", { name: /Doc 2/ })).toBeInTheDocument();
  });

  it("a later page that fails keeps the loaded documents and retries that page", async () => {
    const user = userEvent.setup();
    const doc = (i: number) =>
      makeDocument({ id: `k${i}`, owner_kind: "project", owner_id: "p1", title: `Doc ${i}` });
    let laterReads = 0;
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents", ({ request }) => {
          const params = new URL(request.url).searchParams;
          if (params.get("kind") === "memory") return HttpResponse.json(makePage([]));
          if (!params.get("cursor")) {
            return HttpResponse.json(makePage([doc(0), doc(1)], "2"));
          }
          return ++laterReads === 1
            ? problemResponse(500, "internal", { title: "Page unavailable" })
            : HttpResponse.json(makePage([doc(2)]));
        }),
        ...handlers,
      ],
    });

    await user.click(await screen.findByRole("button", { name: "Load more" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Page unavailable");
    expect(screen.getByRole("link", { name: /Doc 0/ })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Doc 1/ })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("link", { name: /Doc 2/ })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("reports a list that fails to load", async () => {
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents", () =>
          problemResponse(500, "internal", { title: "Storage unavailable" }),
        ),
        ...handlers,
      ],
    });

    const section = await screen.findByRole("region", { name: "Project documents" });
    expect(await within(section).findByRole("alert")).toHaveTextContent("Storage unavailable");
  });

  it("reports a project that fails to load", async () => {
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("/api/v1/projects/p1", () =>
          problemResponse(404, "not_found", { detail: "Project not found" }),
        ),
        ...handlers,
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Project not found");
  });
});
