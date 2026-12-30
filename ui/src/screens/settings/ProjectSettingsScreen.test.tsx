import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Project } from "../../api/generated/model/project";
import { makeProject } from "../../test/fixtures";
import { problemResponse, sessionHandler, taskTypeListHandler } from "../../test/msw";
import { renderRoute } from "../../test/test-utils";
import { exportFileName } from "./exportFileName";

interface Write {
  ifMatch: string | null;
  key: string | null;
  body: unknown;
}

const base = makeProject({
  id: "p1",
  name: "Space Game",
  description: "A galactic adventure",
  revision: 3,
  settings: {
    proposal_gate: false,
    planning_required: true,
    plan_review: "human",
    work_review: "human",
    memory: true,
  },
});

/** The daemon's copy of the project, which PATCH and archive move forward. */
function daemon(initial: Project = base) {
  const state = { project: initial };
  const writes: Write[] = [];
  const record = async (request: Request) => {
    writes.push({
      ifMatch: request.headers.get("if-match"),
      key: request.headers.get("idempotency-key"),
      body: await request.json(),
    });
  };
  const handlers = [
    sessionHandler(),
    taskTypeListHandler([]),
    http.get("/api/v1/projects/p1", () => HttpResponse.json(state.project)),
  ];
  return { state, writes, record, handlers };
}

const section = (name: string) => screen.findByRole("region", { name });

describe("ProjectSettingsScreen — details and defaults", () => {
  it("saves with the loaded revision, says defaults apply to new work only, and stays open", async () => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.patch("/api/v1/projects/p1", async ({ request }) => {
          await server.record(request);
          const patch = server.writes.at(-1)!.body as Partial<Project>;
          server.state.project = {
            ...server.state.project,
            ...patch,
            revision: server.state.project.revision + 1,
          };
          return HttpResponse.json(server.state.project);
        }),
      ],
    });
    const defaults = await section("Details and defaults");
    expect(
      within(defaults).getByText(/Defaults apply to epics and tasks created from now on/),
    ).toBeInTheDocument();
    const save = within(defaults).getByRole("button", { name: "Save changes" });
    expect(save).toBeDisabled();

    await user.click(within(defaults).getByLabelText("New epics and tasks start as proposals"));
    await user.selectOptions(within(defaults).getByLabelText("Work review"), "agent");
    await user.click(save);

    expect(await within(defaults).findByRole("status")).toHaveTextContent("Changes saved.");
    expect(server.writes[0]).toMatchObject({
      ifMatch: '"3"',
      body: {
        name: "Space Game",
        description: "A galactic adventure",
        settings: {
          proposal_gate: true,
          planning_required: true,
          plan_review: "human",
          work_review: "agent",
          memory: true,
        },
      },
    });

    await user.click(within(defaults).getByLabelText("Planning required"));
    await user.click(save);
    await waitFor(() => expect(server.writes).toHaveLength(2));
    expect(server.writes[1]!.ifMatch).toBe('"4"');
    expect(server.writes[1]!.key).not.toBe(server.writes[0]!.key);
  });

  it("compares a conflicting save and can keep the current version", async () => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.patch("/api/v1/projects/p1", async ({ request }) => {
          await server.record(request);
          if (server.writes.length === 1) {
            server.state.project = { ...base, name: "Their Game", revision: 5 };
            return problemResponse(412, "revision_mismatch");
          }
          return HttpResponse.json({ ...server.state.project, revision: 6 });
        }),
      ],
    });
    const defaults = await section("Details and defaults");
    const name = within(defaults).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "My Game");
    await user.click(within(defaults).getByRole("button", { name: "Save changes" }));

    expect(await within(defaults).findByText("Their Game")).toBeInTheDocument();
    expect(within(defaults).getByText("My Game")).toBeInTheDocument();
    await user.click(within(defaults).getByRole("button", { name: "Discard my changes" }));

    expect(within(defaults).getByLabelText("Name")).toHaveValue("Their Game");
    await user.type(within(defaults).getByLabelText("Description"), "!");
    await user.click(within(defaults).getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(server.writes).toHaveLength(2));
    expect(server.writes[1]!.ifMatch).toBe('"5"');
  });

  it("puts a policy error under its field", async () => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.patch("/api/v1/projects/p1", () =>
          problemResponse(422, "validation_error", {
            errors: [
              { field: "/settings/plan_review", message: "agents cannot review plans here" },
            ],
          }),
        ),
      ],
    });
    const defaults = await section("Details and defaults");
    await user.selectOptions(within(defaults).getByLabelText("Plan review"), "agent");
    await user.click(within(defaults).getByRole("button", { name: "Save changes" }));

    expect(
      await within(defaults).findByText("agents cannot review plans here"),
    ).toBeInTheDocument();
    expect(within(defaults).getByLabelText("Plan review")).toHaveAttribute("aria-invalid", "true");
  });

  it("asks before leaving unsaved changes", async () => {
    const user = userEvent.setup();
    const server = daemon();
    const { router } = renderRoute("/projects/p1/settings", { handlers: server.handlers });
    const defaults = await section("Details and defaults");
    await user.type(within(defaults).getByLabelText("Description"), " Updated.");

    await user.click(
      within(screen.getByRole("navigation", { name: "Breadcrumb" })).getByRole("link", {
        name: "Projects",
      }),
    );

    const dialog = await screen.findByRole("dialog", { name: "Discard your changes?" });
    await user.click(within(dialog).getByRole("button", { name: "Discard changes" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  });

  it("shows the memory switch with its hint as the accessible description", async () => {
    const server = daemon();
    renderRoute("/projects/p1/settings", { handlers: server.handlers });
    const defaults = await section("Details and defaults");

    const checkbox = within(defaults).getByRole("checkbox", { name: "Project memory" });
    expect(checkbox).toBeChecked();
    expect(checkbox).toHaveAccessibleDescription(
      /Tasks receive their epic's accepted learnings and the project memory/,
    );
  });

  it("saves memory off in the settings patch", async () => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.patch("/api/v1/projects/p1", async ({ request }) => {
          await server.record(request);
          const patch = server.writes.at(-1)!.body as Partial<Project>;
          server.state.project = {
            ...server.state.project,
            ...patch,
            revision: server.state.project.revision + 1,
          };
          return HttpResponse.json(server.state.project);
        }),
      ],
    });
    const defaults = await section("Details and defaults");

    await user.click(within(defaults).getByRole("checkbox", { name: "Project memory" }));
    await user.click(within(defaults).getByRole("button", { name: "Save changes" }));

    expect(await within(defaults).findByRole("status")).toHaveTextContent("Changes saved.");
    expect(server.writes[0]).toMatchObject({ body: { settings: { memory: false } } });
  });

  it("lists the project memory row in a conflict view", async () => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.patch("/api/v1/projects/p1", async ({ request }) => {
          await server.record(request);
          server.state.project = {
            ...base,
            name: "Their Game",
            settings: { ...base.settings, memory: false },
            revision: 5,
          };
          return problemResponse(412, "revision_mismatch");
        }),
      ],
    });
    const defaults = await section("Details and defaults");
    const name = within(defaults).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "My Game");
    await user.click(within(defaults).getByRole("button", { name: "Save changes" }));

    // The conflict view shows the remote name; the memory row appears once per pane.
    expect(await within(defaults).findByText("Their Game")).toBeInTheDocument();
    expect(within(defaults).getAllByText("Project memory")).toHaveLength(2);
  });
});

describe("ProjectSettingsScreen — export and archive", () => {
  it("downloads the export through a plain link with a safe file name", async () => {
    renderRoute("/projects/p1/settings", { handlers: daemon().handlers });

    const exportSection = await section("Export");
    const link = within(exportSection).getByRole("link", { name: "Download export" });
    expect(link).toHaveAttribute("href", "/api/v1/projects/p1/export");
    expect(link).toHaveAttribute("download", "space-game.json");
  });

  it("names export files safely", () => {
    expect(exportFileName("Space Game!")).toBe("space-game.json");
    expect(exportFileName("Café Déjà vu")).toBe("cafe-deja-vu.json");
    expect(exportFileName("🚀")).toBe("project.json");
  });

  it("archives with a reason and the loaded revision, then turns read-only", async () => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.post("/api/v1/projects/p1/archive", async ({ request }) => {
          await server.record(request);
          server.state.project = { ...base, archived: true, revision: 4 };
          return HttpResponse.json(server.state.project);
        }),
      ],
    });
    const archive = await section("Archive project");
    await user.click(within(archive).getByRole("button", { name: "Archive project…" }));
    const dialog = screen.getByRole("dialog", { name: "Archive Space Game?" });
    await user.type(within(dialog).getByRole("textbox"), "Shipped");
    await user.click(within(dialog).getByRole("button", { name: "Archive" }));

    expect(
      await screen.findByText(/This project is archived: its settings are read-only/),
    ).toBeInTheDocument();
    expect(server.writes[0]).toMatchObject({ ifMatch: '"3"', body: { reason: "Shipped" } });
    expect(server.writes[0]!.key).toMatch(/^[0-9a-f-]{36}$/);
    expect(screen.queryByRole("region", { name: "Archive project" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("Name")).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Save changes" })).not.toBeInTheDocument();
  });

  it.each([
    ["invalid_state", "Every epic and task must be done or cancelled"],
    ["active_work", "A task still has an active claim or a pending submission"],
  ])("explains a %s refusal and keeps the reason", async (slug, message) => {
    const user = userEvent.setup();
    const server = daemon();
    renderRoute("/projects/p1/settings", {
      handlers: [
        ...server.handlers,
        http.post("/api/v1/projects/p1/archive", () => problemResponse(409, slug)),
      ],
    });
    const archive = await section("Archive project");
    await user.click(within(archive).getByRole("button", { name: "Archive project…" }));
    const dialog = screen.getByRole("dialog", { name: "Archive Space Game?" });
    await user.type(within(dialog).getByRole("textbox"), "Done");
    await user.click(within(dialog).getByRole("button", { name: "Archive" }));

    expect(await within(dialog).findByText(new RegExp(message))).toBeInTheDocument();
    expect(within(dialog).getByRole("textbox")).toHaveValue("Done");
  });
});
