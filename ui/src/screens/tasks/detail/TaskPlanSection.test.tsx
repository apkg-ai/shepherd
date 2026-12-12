import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Task } from "../../../api/generated/model/task";
import {
  agentListHandler,
  documentHandler,
  documentListHandler,
  epicHandler,
  problemResponse,
  projectHandler,
  revisionHandlers,
  sessionHandler,
  submissionListHandler,
  taskHandler,
  taskTypeListHandler,
} from "../../../test/msw";
import {
  makeDocument,
  makeDocumentRevision,
  makeEpic,
  makePage,
  makeProject,
  makeTask,
} from "../../../test/fixtures";
import { renderRoute } from "../../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const epic = makeEpic({ id: "e1", project_id: "p1", goal_id: "" });
const planDoc = makeDocument({
  id: "d1",
  owner_kind: "task",
  owner_id: "t1",
  kind: "plan",
  title: "Parser plan",
  revision: 2,
  latest_revision_id: "pr2",
});
const altDoc = makeDocument({
  id: "d2",
  owner_kind: "task",
  owner_id: "t1",
  kind: "plan",
  title: "Rewrite plan",
  revision: 1,
  latest_revision_id: "pa1",
});
const revisions = [
  makeDocumentRevision({ id: "pr2", document_id: "d1", number: 2 }),
  makeDocumentRevision({ id: "pa1", document_id: "d2", number: 1 }),
];
const selectable = {
  can_plan: false,
  can_execute: false,
  can_review: false,
  reasons: [],
  allowed_actions: ["selectTaskPlan"],
};

function handlers(task: Task) {
  return [
    sessionHandler(),
    agentListHandler(),
    projectHandler(project),
    epicHandler(epic),
    taskHandler(task),
    taskTypeListHandler([]),
    documentListHandler([planDoc, altDoc]),
    documentHandler(planDoc),
    documentHandler(altDoc),
    ...revisionHandlers(revisions),
    submissionListHandler([]),
  ];
}

function captureSelect(respond: () => Response) {
  const calls: { headers: Headers; body: unknown }[] = [];
  const handler = http.post("*/api/v1/projects/:projectId/tasks/t1/plan", async ({ request }) => {
    calls.push({ headers: request.headers, body: await request.json() });
    return respond();
  });
  return { calls, handler };
}

const planSection = () => screen.findByRole("region", { name: "Plan" });

describe("TaskPlanSection", () => {
  it("shows the selected plan revision and its acceptance", async () => {
    const task = makeTask({
      id: "t1",
      project_id: "p1",
      epic_id: "e1",
      selected_plan_revision_ids: ["pr2"],
      accepted_plan_submission_ids: ["s1"],
    });
    renderRoute("/projects/p1/tasks/t1", { handlers: handlers(task) });

    const section = await planSection();
    expect(
      await within(section).findByRole("link", { name: "Parser plan · revision 2" }),
    ).toHaveAttribute("href", "/projects/p1/documents/d1?revision=pr2");
    expect(within(section).getByRole("link", { name: "Accepted" })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s1",
    );
    expect(await within(section).findByText("Selected")).toBeInTheDocument();
  });

  it("without a plan, offers to write one", async () => {
    const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1" });
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [documentListHandler([]), ...handlers(task)],
    });

    const section = await planSection();
    expect(within(section).getByText("No plan selected yet.")).toBeInTheDocument();
    expect(within(section).getByRole("link", { name: "Write a plan" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/new?owner_kind=task&owner_id=t1&kind=plan",
    );
    expect(within(section).queryByRole("button")).not.toBeInTheDocument();
  });

  it("selecting a plan sends the task revision and the plan revision", async () => {
    const user = userEvent.setup();
    const task = makeTask({
      id: "t1",
      project_id: "p1",
      epic_id: "e1",
      revision: 4,
      eligibility: selectable,
    });
    let current = task;
    const select = captureSelect(() => {
      current = { ...task, revision: 5, selected_plan_revision_ids: ["pr2"] };
      return HttpResponse.json(current);
    });
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        select.handler,
        http.get("*/api/v1/projects/:projectId/tasks/t1", () => HttpResponse.json(current)),
        ...handlers(task),
      ],
    });

    const section = await planSection();
    await user.click(await within(section).findByRole("button", { name: "Use revision 2" }));

    expect(
      await within(section).findByRole("link", { name: "Parser plan · revision 2" }),
    ).toBeInTheDocument();
    expect(select.calls).toHaveLength(1);
    expect(select.calls[0]!.body).toEqual({ document_revision_id: "pr2" });
    expect(select.calls[0]!.headers.get("If-Match")).toBe('"4"');
    expect(select.calls[0]!.headers.get("Idempotency-Key")).toBeTruthy();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("changing an accepted plan asks first, because the task returns to planning", async () => {
    const user = userEvent.setup();
    const task = makeTask({
      id: "t1",
      project_id: "p1",
      epic_id: "e1",
      phase: "execution",
      selected_plan_revision_ids: ["pr2"],
      accepted_plan_submission_ids: ["s1"],
      eligibility: selectable,
    });
    const select = captureSelect(() =>
      HttpResponse.json({ ...task, phase: "planning", selected_plan_revision_ids: ["pa1"] }),
    );
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [select.handler, ...handlers(task)],
    });

    const section = await planSection();
    const use = await within(section).findByRole("button", { name: "Use revision 1" });
    await user.click(use);
    const dialog = screen.getByRole("dialog", { name: "Change the task plan?" });
    expect(dialog).toHaveTextContent("The task goes back to planning");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(select.calls).toHaveLength(0);
    await waitFor(() => expect(use).toHaveFocus());

    await user.click(use);
    await user.click(screen.getByRole("button", { name: "Use this plan" }));
    await waitFor(() => expect(select.calls).toHaveLength(1));
    expect(select.calls[0]!.body).toEqual({ document_revision_id: "pa1" });
  });

  it("a locked plan explains why it cannot change", async () => {
    const user = userEvent.setup();
    const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", eligibility: selectable });
    const select = captureSelect(() => problemResponse(409, "active_work"));
    renderRoute("/projects/p1/tasks/t1", { handlers: [select.handler, ...handlers(task)] });

    const section = await planSection();
    await user.click(await within(section).findByRole("button", { name: "Use revision 2" }));

    expect(await within(section).findByRole("alert")).toHaveTextContent(
      "The plan cannot change while the task is being executed or reviewed.",
    );
  });

  it("a stale task asks the owner to check and retry", async () => {
    const user = userEvent.setup();
    const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", eligibility: selectable });
    const select = captureSelect(() => problemResponse(412, "precondition_failed"));
    renderRoute("/projects/p1/tasks/t1", { handlers: [select.handler, ...handlers(task)] });

    const section = await planSection();
    await user.click(await within(section).findByRole("button", { name: "Use revision 2" }));

    expect(await within(section).findByRole("alert")).toHaveTextContent(
      "The task changed since it was loaded.",
    );
  });

  it("other refusals show the server's explanation", async () => {
    const user = userEvent.setup();
    const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", eligibility: selectable });
    const select = captureSelect(() =>
      problemResponse(409, "terminal", { detail: "the task is done" }),
    );
    renderRoute("/projects/p1/tasks/t1", { handlers: [select.handler, ...handlers(task)] });

    const section = await planSection();
    await user.click(await within(section).findByRole("button", { name: "Use revision 2" }));

    expect(await within(section).findByRole("alert")).toHaveTextContent("the task is done");
  });

  it("is absent when the task needs no planning", async () => {
    const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", planning_required: false });
    renderRoute("/projects/p1/tasks/t1", { handlers: handlers(task) });

    expect(await screen.findByRole("region", { name: "Documents" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Plan" })).not.toBeInTheDocument();
  });

  it("reports a selected revision that fails to load", async () => {
    const task = makeTask({
      id: "t1",
      project_id: "p1",
      epic_id: "e1",
      selected_plan_revision_ids: ["gone"],
    });
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/document-revisions/gone", () =>
          problemResponse(404, "not_found", { detail: "Revision not found" }),
        ),
        ...handlers(task),
      ],
    });

    const section = await planSection();
    expect(await within(section).findByRole("alert")).toHaveTextContent("Revision not found");
  });

  it("reports a selected plan's document that fails to load, with a retry", async () => {
    const user = userEvent.setup();
    const task = makeTask({
      id: "t1",
      project_id: "p1",
      epic_id: "e1",
      selected_plan_revision_ids: ["pr2"],
    });
    let reads = 0;
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents/d1", () =>
          ++reads === 1
            ? problemResponse(500, "internal", { title: "Document unavailable" })
            : HttpResponse.json(planDoc),
        ),
        ...handlers(task),
      ],
    });

    const section = await planSection();
    expect(await within(section).findByRole("alert")).toHaveTextContent("Document unavailable");
    await user.click(within(section).getByRole("button", { name: "Retry" }));
    expect(
      await within(section).findByRole("link", { name: "Parser plan · revision 2" }),
    ).toBeInTheDocument();
  });

  it("pages through a task's plans", async () => {
    const user = userEvent.setup();
    const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", eligibility: selectable });
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents", ({ request }) =>
          HttpResponse.json(
            new URL(request.url).searchParams.get("cursor")
              ? makePage([altDoc])
              : makePage([planDoc], "next"),
          ),
        ),
        ...handlers(task),
      ],
    });

    const section = await planSection();
    await within(section).findByRole("link", { name: "Parser plan (latest: revision 2)" });
    expect(within(section).queryByRole("link", { name: /Rewrite plan/ })).not.toBeInTheDocument();
    await user.click(within(section).getByRole("button", { name: "Load more" }));
    expect(
      await within(section).findByRole("link", { name: "Rewrite plan (latest: revision 1)" }),
    ).toBeInTheDocument();
  });
});
