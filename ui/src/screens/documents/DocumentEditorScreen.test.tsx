import { http, HttpResponse } from "msw";
import { focusManager } from "@tanstack/react-query";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import {
  agentListHandler,
  documentHandler,
  documentListHandler,
  epicHandler,
  problemResponse,
  projectHandler,
  revisionHandlers,
  revisionListHandler,
  sessionHandler,
  taskHandler,
} from "../../test/msw";
import { FakeEventSource } from "../../test/fakeEventSource";
import {
  makeDocument,
  makeDocumentRevision,
  makeEpic,
  makeEvent,
  makeProject,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const task = makeTask({ id: "t1", project_id: "p1", title: "Write the parser" });
const latest = makeDocumentRevision({
  id: "r2",
  document_id: "d1",
  number: 2,
  body: "Tokenize, then parse.",
  links: ["https://example.com/spec"],
});
const document = makeDocument({
  id: "d1",
  project_id: "p1",
  owner_kind: "task",
  owner_id: "t1",
  kind: "plan",
  title: "Parser plan",
  revision: 2,
  latest_revision_id: "r2",
});

const baseHandlers = [
  sessionHandler(),
  agentListHandler(),
  projectHandler(project),
  taskHandler(task),
  documentListHandler([]),
];

interface Call {
  headers: Headers;
  body: unknown;
}

function capture(path: string, respond: (call: number) => Response | Promise<Response>) {
  const calls: Call[] = [];
  const handler = http.post(path, async ({ request }) => {
    calls.push({ headers: request.headers, body: await request.json() });
    return respond(calls.length);
  });
  return { calls, handler };
}

const createPath = "*/api/v1/projects/:projectId/documents";
const revisePath = "*/api/v1/projects/:projectId/documents/d1/revisions";
const newPlan = "/projects/p1/documents/new?owner_kind=task&owner_id=t1&kind=plan";

describe("DocumentEditorScreen — create", () => {
  it("creates a plan for a task with the kind fixed by the link", async () => {
    const user = userEvent.setup();
    const created = makeDocument({ id: "d9", project_id: "p1", title: "Parser plan" });
    const post = capture(createPath, () => HttpResponse.json(created, { status: 201 }));
    const { router } = renderRoute(newPlan, {
      handlers: [...baseHandlers, post.handler, documentHandler(created)],
    });

    expect(await screen.findByRole("heading", { name: "New document" })).toBeInTheDocument();
    expect(await screen.findByText("For Write the parser")).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Kind" })).toHaveValue("plan");
    expect(screen.getByRole("combobox", { name: "Kind" })).toBeDisabled();

    await user.type(screen.getByLabelText("Title"), "Parser plan");
    await user.type(screen.getByLabelText("Body"), "# Goal");
    await user.type(screen.getByLabelText("Links"), "https://example.com/spec{enter}");
    expect(screen.getByText("6 of 65536 characters")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Create document" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/d9"));
    expect(post.calls).toHaveLength(1);
    expect(post.calls[0]!.body).toEqual({
      owner_kind: "task",
      owner_id: "t1",
      kind: "plan",
      title: "Parser plan",
      body: "# Goal",
      links: ["https://example.com/spec"],
    });
    expect(post.calls[0]!.headers.get("Idempotency-Key")).toBeTruthy();
    expect(post.calls[0]!.headers.get("If-Match")).toBeNull();
  });

  it("lets the author pick the kind when the link does not fix it", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/documents/new?owner_kind=project&owner_id=p1", {
      handlers: baseHandlers,
    });

    const kind = await screen.findByRole("combobox", { name: "Kind" });
    expect(kind).toHaveValue("note");
    expect(kind).toBeEnabled();
    await user.selectOptions(kind, "decision");
    expect(kind).toHaveValue("decision");
    expect(screen.getByText("For Knowledge")).toBeInTheDocument();
  });

  it("creates the project memory when the link fixes kind=memory on the project", async () => {
    const user = userEvent.setup();
    const created = makeDocument({
      id: "m9",
      project_id: "p1",
      owner_kind: "project",
      owner_id: "p1",
      kind: "memory",
      title: "Project memory",
    });
    const post = capture(createPath, () => HttpResponse.json(created, { status: 201 }));
    const { router } = renderRoute(
      "/projects/p1/documents/new?owner_kind=project&owner_id=p1&kind=memory",
      { handlers: [...baseHandlers, post.handler, documentHandler(created)] },
    );

    expect(await screen.findByRole("heading", { name: "New document" })).toBeInTheDocument();
    const kind = screen.getByRole("combobox", { name: "Kind" });
    expect(kind).toHaveValue("memory");
    expect(kind).toBeDisabled();
    expect(within(kind).getByRole("option", { name: "Memory" })).toBeInTheDocument();

    await user.type(screen.getByLabelText("Title"), "Project memory");
    await user.type(screen.getByLabelText("Body"), "## Decisions");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/m9"));
    expect(post.calls[0]!.body).toEqual({
      owner_kind: "project",
      owner_id: "p1",
      kind: "memory",
      title: "Project memory",
      body: "## Decisions",
      links: [],
    });
  });

  it("falls back to note when kind=memory targets a non-project owner", async () => {
    renderRoute("/projects/p1/documents/new?owner_kind=epic&owner_id=e1&kind=memory", {
      handlers: [...baseHandlers, epicHandler(makeEpic({ id: "e1", project_id: "p1" }))],
    });

    const kind = await screen.findByRole("combobox", { name: "Kind" });
    expect(kind).toHaveValue("note");
    expect(kind).toBeEnabled();
  });

  it("inline errors stop an invalid draft before it is sent", async () => {
    const user = userEvent.setup();
    const post = capture(createPath, () => HttpResponse.json({}, { status: 201 }));
    renderRoute(newPlan, { handlers: [...baseHandlers, post.handler] });

    await user.type(await screen.findByLabelText("Links"), "javascript:alert(1)");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    expect(screen.getByText("Enter a title.")).toBeInTheDocument();
    expect(
      screen.getByText("“javascript:alert(1)” is not an http(s) link without credentials."),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Title")).toHaveAttribute("aria-invalid", "true");
    expect(post.calls).toHaveLength(0);
  });

  it("a refused create keeps the draft and explains why", async () => {
    const user = userEvent.setup();
    const post = capture(createPath, () => problemResponse(409, "terminal"));
    renderRoute(newPlan, { handlers: [...baseHandlers, post.handler] });

    await user.type(await screen.findByLabelText("Title"), "Late plan");
    await user.type(screen.getByLabelText("Body"), "Still useful");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This work is finished or archived, so only notes can be added to it.",
    );
    expect(screen.getByLabelText("Title")).toHaveValue("Late plan");
    expect(screen.getByLabelText("Body")).toHaveValue("Still useful");
  });

  it("transport retry reuses the key", async () => {
    const user = userEvent.setup();
    const created = makeDocument({ id: "d9", project_id: "p1" });
    const post = capture(createPath, (call) =>
      call === 1
        ? problemResponse(500, "internal", { title: "Server error" })
        : HttpResponse.json(created, { status: 201 }),
    );
    const { router } = renderRoute(newPlan, {
      handlers: [...baseHandlers, post.handler, documentHandler(created)],
    });

    await user.type(await screen.findByLabelText("Title"), "Parser plan");
    await user.click(screen.getByRole("button", { name: "Create document" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Server error");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/d9"));
    expect(post.calls.map((call) => call.headers.get("Idempotency-Key"))).toEqual([
      post.calls[0]!.headers.get("Idempotency-Key"),
      post.calls[0]!.headers.get("Idempotency-Key"),
    ]);
  });

  it("a replayed key with a changed draft warns about a possible duplicate", async () => {
    const user = userEvent.setup();
    const post = capture(createPath, () => problemResponse(409, "idempotency_conflict"));
    renderRoute(newPlan, { handlers: [...baseHandlers, post.handler] });

    await user.type(await screen.findByLabelText("Title"), "Parser plan");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "An earlier attempt may already have saved this document.",
    );
  });

  it("server field errors show beside their field", async () => {
    const user = userEvent.setup();
    const post = capture(createPath, () =>
      problemResponse(422, "validation_error", {
        errors: [{ field: "/title", message: "must not be blank" }],
      }),
    );
    renderRoute(newPlan, { handlers: [...baseHandlers, post.handler] });

    await user.type(await screen.findByLabelText("Title"), "x");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    expect(await screen.findByText("must not be blank")).toBeInTheDocument();
  });

  it("a server error on a field the form does not show still explains itself", async () => {
    const user = userEvent.setup();
    const post = capture(createPath, () =>
      problemResponse(422, "validation_error", {
        detail: "owner_id is archived",
        errors: [{ field: "/owner_id", message: "is archived" }],
      }),
    );
    renderRoute(newPlan, { handlers: [...baseHandlers, post.handler] });

    await user.type(await screen.findByLabelText("Title"), "x");
    await user.click(screen.getByRole("button", { name: "Create document" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("owner_id is archived");
  });

  it("a link to an unknown owner explains and offers a way back", async () => {
    renderRoute("/projects/p1/documents/new?owner_kind=goal&owner_id=g1", {
      handlers: baseHandlers,
    });

    expect(
      await screen.findByText(
        "This link does not point to a project, epic or task in this project.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to the project" })).toHaveAttribute(
      "href",
      "/projects/p1",
    );
  });

  it("a project owner must be this project", async () => {
    renderRoute("/projects/p1/documents/new?owner_kind=project&owner_id=p2", {
      handlers: baseHandlers,
    });

    expect(
      await screen.findByText(
        "This link does not point to a project, epic or task in this project.",
      ),
    ).toBeInTheDocument();
  });

  it("reports an owner that cannot be loaded", async () => {
    renderRoute("/projects/p1/documents/new?owner_kind=epic&owner_id=e404", {
      handlers: [
        ...baseHandlers,
        http.get("*/api/v1/projects/:projectId/epics/e404", () =>
          problemResponse(404, "not_found", { detail: "Epic not found" }),
        ),
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Epic not found");
  });

  it("previews the body through keyboard-operable tabs", async () => {
    const user = userEvent.setup();
    renderRoute(newPlan, { handlers: baseHandlers });

    await user.type(await screen.findByLabelText("Body"), "## Steps");
    const write = screen.getByRole("tab", { name: "Write" });
    expect(write).toHaveAttribute("aria-selected", "true");
    write.focus();
    await user.keyboard("{ArrowRight}");

    expect(screen.getByRole("tab", { name: "Preview" })).toHaveFocus();
    expect(screen.getByRole("heading", { name: "Steps", level: 4 })).toBeInTheDocument();
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByLabelText("Body")).toHaveValue("## Steps");
  });

  it("an empty preview says so", async () => {
    const user = userEvent.setup();
    renderRoute(newPlan, { handlers: baseHandlers });

    await user.click(await screen.findByRole("tab", { name: "Preview" }));
    expect(screen.getByText("Nothing to preview yet.")).toBeInTheDocument();
  });
});

describe("DocumentEditorScreen — revise", () => {
  const reviseHandlers = (current = { document, latest }) => [
    ...baseHandlers,
    http.get("*/api/v1/projects/:projectId/documents/d1", () =>
      HttpResponse.json(current.document),
    ),
    http.get("*/api/v1/projects/:projectId/document-revisions/:revisionId", ({ params }) =>
      params.revisionId === current.latest.id
        ? HttpResponse.json(current.latest)
        : problemResponse(404, "not_found"),
    ),
    revisionListHandler("d1", [latest]),
  ];

  it("a new revision starts from the latest and is guarded by the document revision", async () => {
    const user = userEvent.setup();
    const saved = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3 });
    const post = capture(revisePath, () => HttpResponse.json(saved, { status: 201 }));
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(), post.handler, ...revisionHandlers([saved])],
    });

    expect(
      await screen.findByRole("heading", { name: "New revision of Parser plan" }),
    ).toBeInTheDocument();
    expect(screen.getByText("Starting from revision 2.")).toBeInTheDocument();
    expect(screen.queryByLabelText("Title")).not.toBeInTheDocument();
    const body = screen.getByLabelText("Body");
    expect(body).toHaveValue("Tokenize, then parse.");
    expect(screen.getByLabelText("Links")).toHaveValue("https://example.com/spec");

    await user.type(body, " Then check.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));

    await waitFor(() => expect(router.state.location.search).toBe("?revision=r3"));
    expect(router.state.location.pathname).toBe("/projects/p1/documents/d1");
    expect(post.calls[0]!.body).toEqual({
      body: "Tokenize, then parse. Then check.",
      links: ["https://example.com/spec"],
    });
    expect(post.calls[0]!.headers.get("If-Match")).toBe('"2"');
    expect(post.calls[0]!.headers.get("Idempotency-Key")).toBeTruthy();
  });

  it("412 keeps the local draft beside the current revision", async () => {
    const user = userEvent.setup();
    const current = { document, latest };
    const newer = makeDocumentRevision({
      id: "r3",
      document_id: "d1",
      number: 3,
      body: "Someone else's plan.",
    });
    const post = capture(revisePath, () => {
      current.document = { ...document, revision: 3, latest_revision_id: "r3" };
      current.latest = newer;
      return problemResponse(412, "precondition_failed");
    });
    renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(current), post.handler],
    });

    const body = await screen.findByLabelText("Body");
    await user.clear(body);
    await user.type(body, "My plan.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));

    expect(
      await screen.findByRole("heading", { name: "A newer revision was saved" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Revision 3 was saved while you were editing/)).toBeInTheDocument();
    expect(screen.getByText("My plan.")).toBeInTheDocument();
    expect(screen.getByText("Someone else's plan.")).toBeInTheDocument();
  });

  it("save anyway retries with the new revision and a new key", async () => {
    const user = userEvent.setup();
    const current = { document, latest };
    const newer = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3 });
    const saved = makeDocumentRevision({ id: "r4", document_id: "d1", number: 4 });
    const post = capture(revisePath, (call) => {
      if (call > 1) return HttpResponse.json(saved, { status: 201 });
      current.document = { ...document, revision: 3, latest_revision_id: "r3" };
      current.latest = newer;
      return problemResponse(412, "precondition_failed");
    });
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(current), post.handler, ...revisionHandlers([saved])],
    });

    await user.type(await screen.findByLabelText("Body"), " Mine.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));
    await user.click(await screen.findByRole("button", { name: "Save anyway" }));

    await waitFor(() => expect(router.state.location.search).toBe("?revision=r4"));
    expect(post.calls.map((call) => call.headers.get("If-Match"))).toEqual(['"2"', '"3"']);
    expect(post.calls[1]!.body).toEqual(post.calls[0]!.body);
    expect(post.calls[1]!.headers.get("Idempotency-Key")).not.toBe(
      post.calls[0]!.headers.get("Idempotency-Key"),
    );
  });

  it("discarding after a conflict returns to the document", async () => {
    const user = userEvent.setup();
    const current = { document, latest };
    const post = capture(revisePath, () => {
      current.document = { ...document, revision: 3, latest_revision_id: "r3" };
      current.latest = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3 });
      return problemResponse(412, "precondition_failed");
    });
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(current), post.handler, revisionListHandler("d1", [latest])],
    });

    await user.type(await screen.findByLabelText("Body"), " Mine.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));
    await user.click(await screen.findByRole("button", { name: "Discard my changes" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/d1"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("a locked plan explains active work and keeps the draft", async () => {
    const user = userEvent.setup();
    const post = capture(revisePath, () => problemResponse(409, "active_work"));
    renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(), post.handler],
    });

    await user.type(await screen.findByLabelText("Body"), " More.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This plan is locked while its task is being executed or reviewed.",
    );
    expect(screen.getByLabelText("Body")).toHaveValue("Tokenize, then parse. More.");
  });

  it("leaving a changed draft asks first", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: reviseHandlers(),
    });

    await user.type(await screen.findByLabelText("Body"), " More.");
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    const dialog = await screen.findByRole("dialog", { name: "Discard your draft?" });
    await user.click(screen.getAllByRole("button", { name: "Cancel" }).at(-1)!);
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    expect(router.state.location.pathname).toBe("/projects/p1/documents/d1/edit");
    expect(screen.getByLabelText("Body")).toHaveValue("Tokenize, then parse. More.");

    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(await screen.findByRole("button", { name: "Discard draft" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/d1"));
  });

  it("an unchanged draft leaves without asking", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: reviseHandlers(),
    });

    await user.click(await screen.findByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/d1"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("moving to another document's editor starts from that document", async () => {
    const other = makeDocument({
      id: "d9",
      project_id: "p1",
      owner_kind: "task",
      owner_id: "t1",
      kind: "note",
      title: "Other note",
      revision: 5,
      latest_revision_id: "r9",
    });
    const r9 = makeDocumentRevision({ id: "r9", document_id: "d9", number: 5, body: "Other." });
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...revisionHandlers([r9]), documentHandler(other), ...reviseHandlers()],
    });

    expect(await screen.findByLabelText("Body")).toHaveValue("Tokenize, then parse.");
    await act(() => router.navigate("/projects/p1/documents/d9/edit"));

    expect(
      await screen.findByRole("heading", { name: "New revision of Other note" }),
    ).toBeInTheDocument();
    expect(await screen.findByText("Starting from revision 5.")).toBeInTheDocument();
    expect(screen.getByLabelText("Body")).toHaveValue("Other.");
  });

  it("a failed background refresh while reconnecting keeps the draft", async () => {
    const user = userEvent.setup();
    let reads = 0;
    renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents/d1", () =>
          ++reads > 1
            ? problemResponse(500, "internal", { title: "Refresh failed" })
            : HttpResponse.json(document),
        ),
        ...reviseHandlers(),
      ],
    });
    await user.type(await screen.findByLabelText("Body"), " Mine.");
    // Without the feed, cached queries age out again.
    act(() => FakeEventSource.latest().fail());

    // Past the stale time, a window focus refetches the document, which fails.
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      vi.setSystemTime(Date.now() + 60_000);
      act(() => {
        focusManager.setFocused(false);
        focusManager.setFocused(true);
      });
      await waitFor(() => expect(reads).toBe(2));
      await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    } finally {
      vi.useRealTimers();
      focusManager.setFocused(undefined);
    }

    expect(screen.queryByText("Refresh failed")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Body")).toHaveValue("Tokenize, then parse. Mine.");
  });

  it("fields are read-only while a save is in flight", async () => {
    const user = userEvent.setup();
    let respond!: () => void;
    const saved = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3 });
    const post = capture(
      revisePath,
      () =>
        new Promise<Response>((resolve) => {
          respond = () => resolve(HttpResponse.json(saved, { status: 201 }));
        }),
    );
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(), post.handler, ...revisionHandlers([saved])],
    });

    const body = await screen.findByLabelText("Body");
    await user.type(body, " Sent.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));
    await waitFor(() => expect(post.calls).toHaveLength(1));

    expect(body).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Links")).toHaveAttribute("readonly");
    await user.type(body, " Lost?");
    expect(body).toHaveValue("Tokenize, then parse. Sent.");

    respond();
    await waitFor(() => expect(router.state.location.search).toBe("?revision=r3"));
  });

  it("leaving from the conflict view still asks first", async () => {
    const user = userEvent.setup();
    const current = { document, latest };
    const post = capture(revisePath, () => {
      current.document = { ...document, revision: 3, latest_revision_id: "r3" };
      current.latest = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3 });
      return problemResponse(412, "precondition_failed");
    });
    const { router } = renderRoute("/projects/p1/documents/d1/edit", {
      handlers: [...reviseHandlers(current), post.handler, revisionListHandler("d1", [latest])],
    });

    await user.type(await screen.findByLabelText("Body"), " Mine.");
    await user.click(screen.getByRole("button", { name: "Save revision" }));
    await screen.findByRole("heading", { name: "A newer revision was saved" });
    await user.click(screen.getByRole("link", { name: "Parser plan" }));

    expect(await screen.findByRole("dialog", { name: "Discard your draft?" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Discard draft" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/documents/d1"));
  });

  it("reports a document that cannot be loaded", async () => {
    renderRoute("/projects/p1/documents/d404/edit", {
      handlers: [
        ...baseHandlers,
        http.get("*/api/v1/projects/:projectId/documents/d404", () =>
          problemResponse(404, "not_found", { detail: "Document not found" }),
        ),
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Document not found");
  });
});

describe("DocumentEditorScreen — live", () => {
  const P = crypto.randomUUID();
  const D = crypto.randomUUID();
  const T = crypto.randomUUID();

  it("document change event keeps the unsaved draft", async () => {
    const user = userEvent.setup();
    const r2 = makeDocumentRevision({ id: "r2", document_id: D, number: 2, body: "Tokenize." });
    let current = makeDocument({
      id: D,
      project_id: P,
      owner_kind: "task",
      owner_id: T,
      title: "Parser plan",
      revision: 2,
      latest_revision_id: "r2",
    });
    let reads = 0;
    renderRoute(`/projects/${P}/documents/${D}/edit`, {
      handlers: [
        sessionHandler(),
        agentListHandler(),
        projectHandler(makeProject({ id: P, name: "Space Game" })),
        taskHandler(makeTask({ id: T, project_id: P })),
        documentListHandler([]),
        http.get(`*/api/v1/projects/:projectId/documents/${D}`, () => {
          reads++;
          return HttpResponse.json(current);
        }),
        ...revisionHandlers([r2]),
        revisionListHandler(D, [r2]),
      ],
    });
    await user.type(await screen.findByLabelText("Body"), " Mine.");
    expect(reads).toBe(1);

    current = { ...current, title: "Parser plan v2", revision: 3, latest_revision_id: "r3" };
    act(() =>
      FakeEventSource.latest().change(
        makeEvent({
          type: "document.changed",
          project_id: P,
          resource_id: D,
          resource_revision: 3,
          affected_ids: [T],
        }),
      ),
    );

    expect(
      await screen.findByRole("heading", { name: "New revision of Parser plan v2" }),
    ).toBeInTheDocument();
    expect(reads).toBe(2);
    expect(screen.getByText("Starting from revision 2.")).toBeInTheDocument();
    expect(screen.getByLabelText("Body")).toHaveValue("Tokenize. Mine.");
  });
});
