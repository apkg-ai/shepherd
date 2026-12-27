import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { makeProject, makePage, makeSubmission } from "../../test/fixtures";
import {
  sessionHandler,
  pagedListHandler,
  projectListHandler,
  problemResponse,
} from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const project1 = makeProject({ name: "Space Game", description: "A galactic adventure" });
const project2 = makeProject({ name: "Website Redesign" });

describe("ProjectListScreen", () => {
  it("shows project cards when projects exist", async () => {
    renderRoute("/", {
      handlers: [sessionHandler(), projectListHandler([project1, project2])],
    });

    expect(await screen.findByText("Space Game")).toBeInTheDocument();
    expect(screen.getByText("Website Redesign")).toBeInTheDocument();
    expect(screen.getByText("A galactic adventure")).toBeInTheDocument();
  });

  it("reaches the 51st project through Load more", async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 51 }, (_, i) => makeProject({ name: `Project ${i + 1}` }));
    renderRoute("/", { handlers: [sessionHandler(), pagedListHandler("/api/v1/projects", many)] });

    expect(await screen.findByText("Project 50")).toBeInTheDocument();
    expect(screen.queryByText("Project 51")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Load more" }));

    expect(await screen.findByText("Project 51")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
  });

  it("shows empty state with CTA when no projects exist", async () => {
    renderRoute("/", {
      handlers: [sessionHandler(), projectListHandler([])],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    expect(screen.getByText(/A project holds the goals, epics and tasks/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Create your first project" })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Import project" })).toHaveLength(2);
  });

  it("shows each project's epic progress", async () => {
    const counted = makeProject({
      name: "Space Game",
      epic_counts: { total: 3, done: 1, cancelled: 0, waived: 0 },
    });
    renderRoute("/", { handlers: [sessionHandler(), projectListHandler([counted])] });

    const card = await screen.findByRole("link", { name: /Space Game/ });
    expect(within(card).getByText("1 of 3 epics done")).toBeInTheDocument();
    expect(within(card).queryByText("3 epics")).not.toBeInTheDocument();
  });

  it("shows No epics yet for a project without epics", async () => {
    renderRoute("/", { handlers: [sessionHandler(), projectListHandler([project1])] });

    const card = await screen.findByRole("link", { name: /Space Game/ });
    expect(within(card).getByText("No epics yet")).toBeInTheDocument();
  });

  it("shows a waiting tag when reviews are pending", async () => {
    const submissions = [
      makeSubmission({ id: "s1", policy: "human", status: "pending" }),
      makeSubmission({ id: "s2", policy: "human", status: "pending" }),
    ];
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([project1]),
        http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
          const params = new URL(request.url).searchParams;
          const items = submissions.filter(
            (s) =>
              (!params.get("status") || s.status === params.get("status")) &&
              (!params.get("policy") || s.policy === params.get("policy")),
          );
          return HttpResponse.json(makePage(items));
        }),
      ],
    });

    const card = await screen.findByRole("link", { name: /Space Game/ });
    expect(await within(card).findByText("2 waiting for you")).toBeInTheDocument();
  });

  it("caps the waiting tag at 99+ once the count reaches the cap", async () => {
    // One page at the cap: countWaiting stops paging there, per lib/reviewCount.ts.
    const submissions = Array.from({ length: 100 }, (_, i) =>
      makeSubmission({ id: `s${i}`, policy: "human", status: "pending" }),
    );
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([project1]),
        http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
          const params = new URL(request.url).searchParams;
          const items = submissions.filter(
            (s) =>
              (!params.get("status") || s.status === params.get("status")) &&
              (!params.get("policy") || s.policy === params.get("policy")),
          );
          return HttpResponse.json(makePage(items));
        }),
      ],
    });

    const card = await screen.findByRole("link", { name: /Space Game/ });
    expect(await within(card).findByText("99+ waiting for you")).toBeInTheDocument();
    expect(within(card).queryByText("100 waiting for you")).not.toBeInTheDocument();
  });

  it("shows no waiting tag when nothing is pending", async () => {
    const reads = { epics: 0, tasks: 0, submissions: 0 };
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([project2]),
        http.get("*/api/v1/projects/:projectId/epics", () => {
          reads.epics++;
          return HttpResponse.json(makePage([]));
        }),
        http.get("*/api/v1/projects/:projectId/tasks", () => {
          reads.tasks++;
          return HttpResponse.json(makePage([]));
        }),
        http.get("*/api/v1/projects/:projectId/submissions", () => {
          reads.submissions++;
          return HttpResponse.json(makePage([]));
        }),
      ],
    });

    const card = await screen.findByRole("link", { name: /Website Redesign/ });
    await waitFor(() =>
      expect(reads.epics + reads.tasks + reads.submissions).toBeGreaterThanOrEqual(3),
    );
    expect(within(card).queryByText(/waiting for you/)).not.toBeInTheDocument();
  });

  it("shows the waiting tag on an archived project with pending reviews", async () => {
    const archived = makeProject({ name: "Old Game", archived: true });
    const submission = makeSubmission({ id: "s1", policy: "human", status: "pending" });
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([archived]),
        http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
          const params = new URL(request.url).searchParams;
          const items = [submission].filter(
            (s) =>
              (!params.get("status") || s.status === params.get("status")) &&
              (!params.get("policy") || s.policy === params.get("policy")),
          );
          return HttpResponse.json(makePage(items));
        }),
      ],
    });

    const card = await screen.findByRole("link", { name: /Old Game/ });
    expect(within(card).getByText("Archived")).toBeInTheDocument();
    expect(await within(card).findByText("1 waiting for you")).toBeInTheDocument();
  });

  it("lists archived projects only when asked, marked as archived", async () => {
    const user = userEvent.setup();
    const archived = makeProject({ name: "Old Game", archived: true });
    const queries: Array<string | null> = [];
    const { router } = renderRoute("/", {
      handlers: [
        sessionHandler(),
        http.get("/api/v1/projects", ({ request }) => {
          const includeArchived = new URL(request.url).searchParams.get("include_archived");
          queries.push(includeArchived);
          const items = includeArchived === "true" ? [project1, archived] : [project1];
          return HttpResponse.json(makePage(items));
        }),
      ],
    });
    await screen.findByText("Space Game");
    expect(screen.queryByText("Old Game")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Active" })).toHaveAttribute("aria-pressed", "true");
    expect(queries).toEqual([null]);

    await user.click(screen.getByRole("button", { name: "Active and archived" }));

    const card = await screen.findByRole("link", { name: /Old Game/ });
    expect(within(card).getByText("Archived")).toBeInTheDocument();
    expect(screen.getByText("Space Game")).toBeInTheDocument();
    expect(queries).toEqual([null, "true"]);
    expect(router.state.location.search).toBe("?show=all");
  });

  it("project cards link to /projects/:id", async () => {
    renderRoute("/", {
      handlers: [sessionHandler(), projectListHandler([project1])],
    });

    const link = await screen.findByRole("link", { name: /Space Game/ });
    expect(link).toHaveAttribute("href", `/projects/${project1.id}`);
  });

  it("opens the create project dialog and submits", async () => {
    const user = userEvent.setup();
    const created = makeProject({ name: "New Project" });

    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", () => HttpResponse.json(created, { status: 201 })),
        http.get(`/api/v1/projects/${created.id}`, () => HttpResponse.json(created)),
        http.get("/api/v1/projects/:projectId/goals", () => HttpResponse.json(makePage([]))),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    expect(dialog).toBeInTheDocument();

    await user.type(within(dialog).getByLabelText("Name"), "New Project");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("shows validation errors in the create dialog on 422", async () => {
    const user = userEvent.setup();
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", () =>
          problemResponse(422, "validation_error", {
            title: "Validation failed",
            errors: [{ field: "/name", message: "Name is required", code: "required" }],
          }),
        ),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "x");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));

    expect(await within(dialog).findByText("Name is required")).toBeInTheDocument();
  });

  it("closes the create dialog and resets form", async () => {
    const user = userEvent.setup();
    renderRoute("/", { handlers: [sessionHandler(), projectListHandler([])] });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Draft");
    await user.type(within(dialog).getByLabelText("Description"), "Some description");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows the detail of a 422 that names no field in the create dialog", async () => {
    const user = userEvent.setup();
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", () =>
          problemResponse(422, "validation_error", { detail: "name must not be blank" }),
        ),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));
    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "x");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));

    expect(await within(dialog).findByText("name must not be blank")).toBeInTheDocument();
  });

  it("shows generic error in create dialog on non-422 failure", async () => {
    const user = userEvent.setup();
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", () =>
          problemResponse(500, "internal-error", { title: "Server Error" }),
        ),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Test");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));

    expect(await within(dialog).findByText("Server Error")).toBeInTheDocument();
  });

  it("reuses the idempotency key after a non-422 create failure", async () => {
    const user = userEvent.setup();
    const keys: Array<string | null> = [];
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", ({ request }) => {
          keys.push(request.headers.get("idempotency-key"));
          return problemResponse(500, "internal-error", { title: "Server Error" });
        }),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Test");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));
    expect(await within(dialog).findByText("Server Error")).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Create project" }));
    await waitFor(() => expect(keys).toHaveLength(2));
    expect(keys[1]).toBe(keys[0]);
  });

  it("rotates the idempotency key on 422", async () => {
    const user = userEvent.setup();
    const keys: Array<string | null> = [];
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", ({ request }) => {
          keys.push(request.headers.get("idempotency-key"));
          return problemResponse(422, "validation_error", {
            title: "Validation failed",
            errors: [{ field: "/name", message: "Name is required", code: "required" }],
          });
        }),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "x");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));
    expect(await within(dialog).findByText("Name is required")).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Create project" }));
    await waitFor(() => expect(keys).toHaveLength(2));
    expect(keys[1]).not.toBe(keys[0]);
  });

  it("explains an idempotency conflict without rotating the key", async () => {
    const user = userEvent.setup();
    const keys: Array<string | null> = [];
    renderRoute("/", {
      handlers: [
        sessionHandler(),
        projectListHandler([]),
        http.post("/api/v1/projects", ({ request }) => {
          keys.push(request.headers.get("idempotency-key"));
          return problemResponse(409, "idempotency_conflict", {
            title: "Conflict",
            detail: "This idempotency key was already used with a different request.",
          });
        }),
      ],
    });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "New project" }));

    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Test");
    await user.click(within(dialog).getByRole("button", { name: "Create project" }));

    expect(
      await within(dialog).findByText(
        "This idempotency key was already used with a different request.",
      ),
    ).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Create project" }));
    await waitFor(() => expect(keys).toHaveLength(2));
    expect(keys[1]).toBe(keys[0]);
  });
});
