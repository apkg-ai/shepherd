import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  agentListHandler,
  documentHandler,
  problemResponse,
  projectHandler,
  revisionHandlers,
  revisionListHandler,
  sessionHandler,
  taskHandler,
} from "../../test/msw";
import {
  makeActor,
  makeDocument,
  makeDocumentRevision,
  makePage,
  makeProject,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const task = makeTask({ id: "t1", project_id: "p1", title: "Write the parser" });
const agent = makeActor({ id: "a1", kind: "agent", label: "planner" });
const owner = makeActor({ id: "o1", label: "Jo" });
const first = makeDocumentRevision({
  id: "r1",
  document_id: "d1",
  number: 1,
  body: "First draft",
  actor_id: "o1",
});
const second = makeDocumentRevision({
  id: "r2",
  document_id: "d1",
  number: 2,
  body: "## Steps\n\n1. Tokenize\n2. Parse",
  links: ["https://example.com/spec", "javascript:alert(1)"],
  actor_id: "a1",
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

const handlers = (pageSize = 50) => [
  sessionHandler({ actor: owner }),
  agentListHandler([agent]),
  projectHandler(project),
  taskHandler(task),
  documentHandler(document),
  revisionListHandler("d1", [first, second], pageSize),
  ...revisionHandlers([first, second]),
];

describe("DocumentDetailScreen", () => {
  it("shows the latest revision with its author, body and links", async () => {
    renderRoute("/projects/p1/documents/d1", { handlers: handlers() });

    expect(await screen.findByRole("heading", { name: "Parser plan", level: 2 })).toBeVisible();
    expect(screen.getByText("Plan")).toBeInTheDocument();
    expect(await screen.findByRole("link", { name: "Write the parser" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t1",
    );
    expect(await screen.findByRole("heading", { name: "Steps", level: 4 })).toBeInTheDocument();
    expect(await screen.findByText(/Revision 2 · planner \(agent\) ·/)).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: "https://example.com/spec (opens in a new tab)" }),
    ).toHaveAttribute("rel", "noopener noreferrer");
    expect(screen.getByText("javascript:alert(1)").closest("a")).toBeNull();
    expect(screen.getByRole("link", { name: "New revision" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/d1/edit",
    );
  });

  it("selecting an older revision deep-links it and points back to the latest", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/documents/d1", { handlers: handlers() });

    const select = await screen.findByRole("combobox", { name: "Revision" });
    await waitFor(() => expect(within(select).getAllByRole("option")).toHaveLength(2));
    expect(
      within(select)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual([
      expect.stringMatching(/^Revision 2 \(latest\)/),
      expect.stringMatching(/^Revision 1/),
    ]);

    await user.selectOptions(select, "r1");

    expect(router.state.location.search).toBe("?revision=r1");
    expect(await screen.findByText("First draft")).toBeInTheDocument();
    expect(screen.getByText(/Revision 1 · Jo \(you\) ·/)).toBeInTheDocument();
    expect(
      screen.getByText("You are viewing revision 1; revision 2 is the latest.", { exact: false }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("link", { name: "View the latest revision" }));
    await waitFor(() => expect(router.state.location.search).toBe(""));
  });

  it("a deep link to a revision beyond the first page still selects it", async () => {
    renderRoute("/projects/p1/documents/d1?revision=r1", { handlers: handlers(1) });

    expect(await screen.findByText("First draft")).toBeInTheDocument();
    const select = screen.getByRole("combobox", { name: "Revision" });
    await waitFor(() => expect(select).toHaveValue("r1"));
    expect(within(select).getAllByRole("option")).toHaveLength(2);

    await userEvent.setup().click(screen.getByRole("button", { name: "Load more" }));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument(),
    );
    expect(within(select).getAllByRole("option")).toHaveLength(2);
    expect(select).toHaveValue("r1");
  });

  it("refuses a revision that belongs to another document", async () => {
    const foreign = makeDocumentRevision({ id: "rx", document_id: "other", body: "Elsewhere" });
    renderRoute("/projects/p1/documents/d1?revision=rx", {
      handlers: [...handlers(), ...revisionHandlers([foreign])],
    });

    expect(
      await screen.findByText("That revision belongs to another document.", { exact: false }),
    ).toBeInTheDocument();
    expect(screen.queryByText("Elsewhere")).not.toBeInTheDocument();
  });

  it("marks the selected and accepted plan revision", async () => {
    const planned = makeTask({
      ...task,
      selected_plan_revision_ids: ["r2"],
      accepted_plan_submission_ids: ["s1"],
    });
    renderRoute("/projects/p1/documents/d1", { handlers: [taskHandler(planned), ...handlers()] });

    expect(await screen.findByText("Selected plan")).toBeInTheDocument();
    expect(screen.getByText("Accepted")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /as the task plan/ })).not.toBeInTheDocument();
  });

  it("offers an older revision as the task plan", async () => {
    const user = userEvent.setup();
    const planned = makeTask({
      ...task,
      revision: 7,
      selected_plan_revision_ids: ["r2"],
      eligibility: { ...task.eligibility, allowed_actions: ["selectTaskPlan"] },
    });
    const bodies: unknown[] = [];
    let current = planned;
    renderRoute("/projects/p1/documents/d1?revision=r1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/tasks/t1", () => HttpResponse.json(current)),
        http.post("*/api/v1/projects/:projectId/tasks/t1/plan", async ({ request }) => {
          bodies.push(await request.json());
          current = { ...planned, revision: 8, selected_plan_revision_ids: ["r1"] };
          return HttpResponse.json(current);
        }),
        ...handlers(),
      ],
    });

    await user.click(
      await screen.findByRole("button", { name: "Use revision 1 as the task plan" }),
    );

    await waitFor(() => expect(bodies).toEqual([{ document_revision_id: "r1" }]));
    expect(await screen.findByText("Selected plan")).toBeInTheDocument();
  });

  it("shows an empty-body note", async () => {
    const empty = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3, body: " " });
    renderRoute("/projects/p1/documents/d1?revision=r3", {
      handlers: [...handlers(), ...revisionHandlers([empty])],
    });

    expect(await screen.findByText("This revision has no body.")).toBeInTheDocument();
  });

  it("reports a missing document", async () => {
    renderRoute("/projects/p1/documents/gone", {
      handlers: [
        ...handlers(),
        http.get("*/api/v1/projects/:projectId/documents/gone", () =>
          problemResponse(404, "not_found", { detail: "Document not found" }),
        ),
        http.get("*/api/v1/projects/:projectId/documents/gone/revisions", () =>
          problemResponse(404, "not_found"),
        ),
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Document not found");
  });

  it("reports a revision that fails to load", async () => {
    renderRoute("/projects/p1/documents/d1?revision=bad", {
      handlers: [
        ...handlers(),
        http.get("*/api/v1/projects/:projectId/document-revisions/bad", () =>
          problemResponse(404, "not_found", { detail: "Revision not found" }),
        ),
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Revision not found");
  });

  it("a revision history that fails keeps the shown revision and retries", async () => {
    const user = userEvent.setup();
    let reads = 0;
    renderRoute("/projects/p1/documents/d1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents/d1/revisions", () =>
          ++reads === 1
            ? problemResponse(500, "internal", { title: "History unavailable" })
            : HttpResponse.json(makePage([second, first])),
        ),
        ...handlers(),
      ],
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("History unavailable");
    expect(await screen.findByRole("heading", { name: "Steps" })).toBeInTheDocument();
    const select = screen.getByLabelText("Revision");
    expect(within(select).getAllByRole("option")).toHaveLength(1);

    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(within(select).getAllByRole("option")).toHaveLength(2));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});
