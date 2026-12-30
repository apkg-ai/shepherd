import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { TaskType } from "../../api/generated/model/taskType";
import { makePage, makeProject, makeTaskType } from "../../test/fixtures";
import { problemResponse, projectHandler, sessionHandler } from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const feature = makeTaskType({
  id: "tt1",
  key: "feature",
  label: "Feature",
  builtin: true,
  revision: 2,
});
const spike = makeTaskType({ id: "tt2", key: "spike", label: "Spike", archived: true });

interface Write {
  method: string;
  ifMatch: string | null;
  key: string | null;
  body: unknown;
}

function typeRegistry(initial: TaskType[], respond?: (write: Write) => Response | undefined) {
  const state = { types: initial, listQueries: [] as Array<string | null> };
  const writes: Write[] = [];
  const write = async (request: Request) => {
    const entry = {
      method: request.method,
      ifMatch: request.headers.get("if-match"),
      key: request.headers.get("idempotency-key"),
      body: await request.json(),
    };
    writes.push(entry);
    return respond?.(entry);
  };
  const handlers = [
    http.get("/api/v1/projects/p1/task-types", ({ request }) => {
      state.listQueries.push(new URL(request.url).searchParams.get("include_archived"));
      return HttpResponse.json(makePage(state.types));
    }),
    http.post("/api/v1/projects/p1/task-types", async ({ request }) => {
      const answer = await write(request);
      if (answer) return answer;
      const created = makeTaskType({ ...(writes.at(-1)!.body as object), id: "tt3" });
      state.types = [...state.types, created];
      return HttpResponse.json(created, { status: 201 });
    }),
    http.patch("/api/v1/projects/p1/task-types/:typeId", async ({ request, params }) => {
      const answer = await write(request);
      if (answer) return answer;
      state.types = state.types.map((type) =>
        type.id === params.typeId
          ? { ...type, ...(writes.at(-1)!.body as object), revision: type.revision + 1 }
          : type,
      );
      return HttpResponse.json(state.types.find((type) => type.id === params.typeId));
    }),
  ];
  return { state, writes, handlers };
}

async function renderTypes(registry: ReturnType<typeof typeRegistry>, archived = false) {
  renderRoute("/projects/p1/settings", {
    handlers: [
      sessionHandler(),
      projectHandler(makeProject({ id: "p1", name: "Space Game", archived })),
      ...registry.handlers,
    ],
  });
  return screen.findByRole("region", { name: "Task types" });
}

describe("TaskTypeRegistry", () => {
  it("lists every type, archived ones included and marked", async () => {
    const registry = typeRegistry([feature, spike]);
    const types = await renderTypes(registry);

    const rows = await within(types).findAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("Feature");
    expect(within(rows[0]!).getByText("Built-in")).toBeInTheDocument();
    expect(within(rows[1]!).getByText("Archived")).toBeInTheDocument();
    expect(within(rows[1]!).queryByRole("button")).not.toBeInTheDocument();
    expect(registry.state.listQueries[0]).toBe("true");
  });

  it("checks a new key before sending, then creates the type once", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);
    const form = within(types).getByRole("form", { name: "New task type" });

    await user.type(within(form).getByLabelText("Key"), "Bug Fix");
    await user.type(within(form).getByLabelText("Label"), "Bug fix");
    await user.click(within(form).getByRole("button", { name: "Add type" }));
    expect(within(form).getByText(/Start with a lowercase letter/)).toBeInTheDocument();
    expect(registry.writes).toHaveLength(0);

    await user.clear(within(form).getByLabelText("Key"));
    await user.type(within(form).getByLabelText("Key"), "bug_fix");
    await user.click(within(form).getByRole("button", { name: "Add type" }));

    expect(await within(types).findByText("Bug fix")).toBeInTheDocument();
    expect(registry.writes[0]).toMatchObject({ body: { key: "bug_fix", label: "Bug fix" } });
    expect(registry.writes[0]!.key).toMatch(/^[0-9a-f-]{36}$/);
    expect(within(form).getByLabelText("Key")).toHaveValue("");
  });

  it("shows the daemon's verdict on a duplicate key", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature], () =>
      problemResponse(422, "validation_error", {
        errors: [{ field: "/key", message: "a task type with key feature already exists" }],
      }),
    );
    const types = await renderTypes(registry);
    const form = within(types).getByRole("form", { name: "New task type" });

    await user.type(within(form).getByLabelText("Key"), "feature");
    await user.type(within(form).getByLabelText("Label"), "Feature again");
    await user.click(within(form).getByRole("button", { name: "Add type" }));

    expect(
      await within(form).findByText("a task type with key feature already exists"),
    ).toBeInTheDocument();
  });

  it("renames a type against its revision", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);

    await user.click(
      await within(types).findByRole("button", { name: "Rename Feature (feature)" }),
    );
    const field = within(types).getByLabelText("New label for feature");
    await user.clear(field);
    await user.type(field, "Story");
    await user.click(within(types).getByRole("button", { name: "Save" }));

    expect(await within(types).findByText("Story")).toBeInTheDocument();
    expect(registry.writes[0]).toMatchObject({ ifMatch: '"2"', body: { label: "Story" } });
  });

  it("archives a type only after saying it is permanent", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);

    await user.click(
      await within(types).findByRole("button", { name: "Archive Feature (feature)" }),
    );
    const dialog = screen.getByRole("dialog", { name: "Archive the Feature type?" });
    expect(dialog).toHaveTextContent("This cannot be undone.");
    await user.click(within(dialog).getByRole("button", { name: "Archive" }));

    expect(await within(types).findByText("Archived")).toBeInTheDocument();
    expect(registry.writes[0]).toMatchObject({ ifMatch: '"2"', body: { archived: true } });
  });

  it("explains a type that changed meanwhile and refreshes it", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature], () => problemResponse(412, "revision_mismatch"));
    const types = await renderTypes(registry);
    await user.click(
      await within(types).findByRole("button", { name: "Rename Feature (feature)" }),
    );
    await user.type(within(types).getByLabelText("New label for feature"), "!");

    await user.click(within(types).getByRole("button", { name: "Save" }));

    expect(await within(types).findByText(/This type changed in the meantime/)).toBeInTheDocument();
    await waitFor(() => expect(registry.state.listQueries.length).toBeGreaterThan(1));
  });

  it("is read-only in an archived project", async () => {
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry, true);

    await within(types).findByText("Feature");
    expect(within(types).queryByRole("button")).not.toBeInTheDocument();
    expect(within(types).queryByRole("form")).not.toBeInTheDocument();
  });

  it("sends the pull request flag when the toggle is checked at creation", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);
    const form = within(types).getByRole("form", { name: "New task type" });

    await user.type(within(form).getByLabelText("Key"), "bug_fix");
    await user.type(within(form).getByLabelText("Label"), "Bug fix");
    await user.click(within(form).getByLabelText("Requires a pull request"));
    await user.click(within(form).getByRole("button", { name: "Add type" }));

    await within(types).findByText("Bug fix");
    expect(registry.writes[0]).toMatchObject({
      body: { key: "bug_fix", label: "Bug fix", requires_pull_request: true },
    });
  });

  it("patches the pull request flag from the row toggle", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);

    const row = (await within(types).findAllByRole("listitem"))[0]!;
    await user.click(within(row).getByLabelText("Requires a pull request"));

    await waitFor(() => expect(registry.writes).toHaveLength(1));
    expect(registry.writes[0]).toMatchObject({
      ifMatch: '"2"',
      body: { requires_pull_request: true },
    });
  });

  it("patches the runs-last flag from the row toggle", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);

    const row = (await within(types).findAllByRole("listitem"))[0]!;
    await user.click(within(row).getByLabelText("Runs last"));

    await waitFor(() => expect(registry.writes).toHaveLength(1));
    expect(registry.writes[0]).toMatchObject({ ifMatch: '"2"', body: { runs_last: true } });
  });

  it("sends the runs-last flag when checked at creation", async () => {
    const user = userEvent.setup();
    const registry = typeRegistry([feature]);
    const types = await renderTypes(registry);
    const form = within(types).getByRole("form", { name: "New task type" });

    await user.type(within(form).getByLabelText("Key"), "memory");
    await user.type(within(form).getByLabelText("Label"), "Memory");
    await user.click(within(form).getByLabelText("Runs last"));
    await user.click(within(form).getByRole("button", { name: "Add type" }));

    await within(types).findByText("Memory");
    expect(registry.writes[0]).toMatchObject({
      body: { key: "memory", label: "Memory", runs_last: true },
    });
  });

  it("shows the runs-last badge on a type that cannot be edited", async () => {
    const archived = makeTaskType({
      id: "tt3",
      key: "memory",
      label: "Memory",
      archived: true,
      runs_last: true,
    });
    const registry = typeRegistry([feature, archived]);
    const types = await renderTypes(registry);

    const rows = await within(types).findAllByRole("listitem");
    // The badge is a span; the editable row's checkbox label is a <label> with the same text.
    expect(within(rows[1]!).getByText("Runs last", { selector: "span" })).toBeInTheDocument();
    expect(within(rows[0]!).queryByText("Runs last", { selector: "span" })).toBeNull();
  });

  it("locks rename and archive while the flag change is saving", async () => {
    const user = userEvent.setup();
    let finish!: () => void;
    const saved = new Promise<void>((resolve) => {
      finish = resolve;
    });
    const registry = typeRegistry([feature]);
    const held = http.patch("/api/v1/projects/p1/task-types/tt1", async () => {
      await saved;
      return HttpResponse.json({ ...feature, requires_pull_request: true, revision: 3 });
    });
    const types = await renderTypes({ ...registry, handlers: [held, ...registry.handlers] });

    const row = (await within(types).findAllByRole("listitem"))[0]!;
    await user.click(within(row).getByLabelText("Requires a pull request"));

    expect(within(row).getByRole("button", { name: /Rename/ })).toBeDisabled();
    expect(within(row).getByRole("button", { name: /Archive/ })).toBeDisabled();
    finish();
    await waitFor(() => expect(within(row).getByRole("button", { name: /Rename/ })).toBeEnabled());
  });
});
