import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Submission } from "../../api/generated/model/submission";
import type { Task } from "../../api/generated/model/task";
import {
  agentListHandler,
  documentHandler,
  problemResponse,
  projectHandler,
  revisionHandlers,
  reviewListHandler,
  sessionHandler,
  submissionHandler,
  submissionListHandler,
  taskHandler,
  taskSessionListHandler,
} from "../../test/msw";
import {
  makeActor,
  makeDocument,
  makeDocumentRevision,
  makeProject,
  makeReview,
  makeSession,
  makeSubmission,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const owner = makeActor({ id: "o1", label: "Jo" });
const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const reviewable = (overrides?: Partial<Task>) =>
  makeTask({
    id: "t1",
    project_id: "p1",
    title: "Wire the parser",
    phase: "plan_review",
    eligibility: {
      can_plan: false,
      can_execute: false,
      can_review: true,
      reasons: [],
      allowed_actions: ["reviewSubmission"],
    },
    ...overrides,
  });
const plan = makeDocument({
  id: "d1",
  kind: "plan",
  title: "Parser plan",
  latest_revision_id: "r3",
});
const r1 = makeDocumentRevision({
  id: "r1",
  document_id: "d1",
  number: 1,
  body: "Step one\nShip it",
});
const r2 = makeDocumentRevision({
  id: "r2",
  document_id: "d1",
  number: 2,
  body: "Step one\nTest it\nShip it",
});
const r3 = makeDocumentRevision({
  id: "r3",
  document_id: "d1",
  number: 3,
  body: "Latest draft, not submitted",
});
const pending = makeSubmission({
  id: "s1",
  task_id: "t1",
  kind: "plan",
  revision: 3,
  producer_id: "a1",
  session_id: "se1",
  document_revision_ids: ["r2"],
  created_context_revision: 7,
});
const session = makeSession({
  id: "se1",
  task_id: "t1",
  summary: "Planned the parser in two steps.",
  links: ["https://example.com/ci/1", "javascript:alert(1)"],
});

const handlers = (submission: Submission = pending, task: Task = reviewable()) => [
  sessionHandler({ actor: owner }),
  agentListHandler([agent]),
  projectHandler(makeProject({ id: "p1", name: "Shepherd" })),
  submissionHandler(submission),
  submissionListHandler([submission]),
  reviewListHandler([]),
  taskHandler(task),
  taskSessionListHandler([session]),
  documentHandler(plan),
  ...revisionHandlers([r1, r2, r3]),
];

function captureCommand(path: "reviews" | "withdraw", respond: () => Response) {
  const calls: { body: unknown; ifMatch: string | null; key: string | null }[] = [];
  const handler = http.post(
    `*/api/v1/projects/:projectId/submissions/s1/${path}`,
    async ({ request }) => {
      calls.push({
        body: await request.json(),
        ifMatch: request.headers.get("If-Match"),
        key: request.headers.get("Idempotency-Key"),
      });
      return respond();
    },
  );
  return { calls, handler };
}

const dialog = () => screen.findByRole("dialog");

describe("SubmissionDetailScreen", () => {
  it("puts the status and the decision actions in the Decision region, before the report", async () => {
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers() });

    const decision = await screen.findByRole("region", { name: "Decision" });
    expect(decision).toHaveTextContent("Pending review");
    expect(within(decision).getByRole("button", { name: "Approve" })).toBeInTheDocument();
    expect(within(decision).getByRole("button", { name: "Request changes" })).toBeInTheDocument();

    const report = await screen.findByRole("heading", { name: "Report" });
    expect(
      decision.compareDocumentPosition(report) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("moves the closed notice into the Decision region", async () => {
    const decided = { ...pending, status: "rejected" as const };
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers(decided) });

    const decision = await screen.findByRole("region", { name: "Decision" });
    const notices = screen.getAllByText(/Changes were requested on this submission/);
    expect(notices).toHaveLength(1);
    expect(
      within(decision).getByText(/Changes were requested on this submission/),
    ).toBeInTheDocument();
    expect(within(decision).getByText("Changes requested")).toBeInTheDocument();
  });

  it("review display uses the exact submitted revision", async () => {
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers() });

    expect(await screen.findByRole("heading", { name: "Plan submission" })).toBeInTheDocument();
    expect(screen.getByText("For task Wire the parser")).toBeInTheDocument();
    expect(screen.getByText("Task revision 7")).toBeInTheDocument();
    expect(await screen.findByText(/Step one Test it/)).toBeInTheDocument();
    expect(screen.queryByText("Latest draft, not submitted")).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open revision 2" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/d1?revision=r2",
    );
    expect(await screen.findByText("Planned the parser in two steps.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /example\.com\/ci\/1/ })).toHaveAttribute(
      "href",
      "https://example.com/ci/1",
    );
    expect(screen.getByText("javascript:alert(1)").closest("a")).toBeNull();
    expect(await screen.findByText("builder (agent)")).toBeInTheDocument();
    expect(screen.getByText("No reviews yet.")).toBeInTheDocument();
  });

  it("shows the pull request link first when the report carries one", async () => {
    const withPr = makeSession({
      id: "se1",
      task_id: "t1",
      summary: "Planned the parser in two steps.",
      pull_request_url: "https://git.example/pr/42",
      links: ["https://example.com/ci/1"],
    });
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        sessionHandler({ actor: owner }),
        agentListHandler([agent]),
        projectHandler(makeProject({ id: "p1", name: "Shepherd" })),
        submissionHandler(pending),
        submissionListHandler([pending]),
        reviewListHandler([]),
        taskHandler(reviewable()),
        taskSessionListHandler([withPr]),
        documentHandler(plan),
        ...revisionHandlers([r1, r2, r3]),
      ],
    });

    const report = await screen.findByRole("heading", { name: "Report" });
    const section = report.closest("section")!;
    const prLink = await within(section).findByRole("link", { name: /git\.example\/pr\/42/ });
    expect(prLink).toHaveAttribute("href", "https://git.example/pr/42");
    expect(within(section).getByText(/Pull request:/)).toBeInTheDocument();
    // The PR link precedes the summary text and the other links.
    const html = section.innerHTML;
    expect(html.indexOf("git.example/pr/42")).toBeLessThan(html.indexOf("Planned the parser"));
    expect(html.indexOf("git.example/pr/42")).toBeLessThan(html.indexOf("example.com/ci/1"));
  });

  it("renders the report's learnings as Markdown", async () => {
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        taskSessionListHandler([{ ...session, learnings: "Keep **retries** idempotent." }]),
        ...handlers(),
      ],
    });

    const report = await screen.findByRole("region", { name: "Report" });
    expect(await within(report).findByText("Learnings")).toBeInTheDocument();
    expect(within(report).getByText("retries").tagName).toBe("STRONG");
  });

  it("renders no learnings block when the session reported none", async () => {
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers() });

    const report = await screen.findByRole("region", { name: "Report" });
    await within(report).findByText("Planned the parser in two steps.");
    expect(within(report).queryByText("Learnings")).not.toBeInTheDocument();
  });

  it("approves with an optional note and becomes read-only", async () => {
    const user = userEvent.setup();
    let current = pending;
    const approve = captureCommand("reviews", () => {
      current = { ...pending, revision: 4, status: "accepted" };
      return HttpResponse.json(makeReview({ submission_id: "s1", actor_id: "o1" }), {
        status: 201,
      });
    });
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        approve.handler,
        http.get("*/api/v1/projects/:projectId/submissions/s1", () => HttpResponse.json(current)),
        ...handlers(),
      ],
    });

    await user.click(await screen.findByRole("button", { name: "Approve" }));
    const form = await dialog();
    expect(
      within(form).getByRole("heading", { name: "Approve this submission" }),
    ).toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Approve" }));

    await waitFor(() => expect(approve.calls).toHaveLength(1));
    expect(approve.calls[0]).toMatchObject({
      body: { decision: "approve", reason: "" },
      ifMatch: '"3"',
    });
    expect(approve.calls[0]!.key).toBeTruthy();
    expect(
      await screen.findByText("This submission was accepted. It is read-only."),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Approve" })).not.toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "Plan submission" })).toHaveFocus(),
    );
  });

  it("request changes needs a reason and keeps it after a failure", async () => {
    const user = userEvent.setup();
    let fail = true;
    const reject = captureCommand("reviews", () =>
      fail
        ? problemResponse(500, "internal", { title: "Server error" })
        : HttpResponse.json(makeReview({ decision: "reject" }), { status: 201 }),
    );
    renderRoute("/projects/p1/submissions/s1", { handlers: [reject.handler, ...handlers()] });

    await user.click(await screen.findByRole("button", { name: "Request changes" }));
    const form = await dialog();
    const send = within(form).getByRole("button", { name: "Request changes" });
    expect(send).toBeDisabled();
    await user.type(within(form).getByLabelText("What needs to change"), "Add tests");
    await user.click(send);

    expect(await within(form).findByRole("alert")).toHaveTextContent("Server error");
    expect(within(form).getByLabelText("What needs to change")).toHaveValue("Add tests");
    fail = false;
    await user.click(send);

    await waitFor(() => expect(reject.calls).toHaveLength(2));
    expect(reject.calls[0]!.body).toEqual({ decision: "reject", reason: "Add tests" });
    // An unknown outcome is retried as the same intent.
    expect(reject.calls[1]!.key).toBe(reject.calls[0]!.key);
  });

  it("agent-policy submission offers no decision and explains why", async () => {
    const task = reviewable({
      eligibility: {
        can_plan: false,
        can_execute: false,
        can_review: false,
        reasons: [{ code: "reviewer_policy", resource_id: "s1", message: "policy" }],
        allowed_actions: [],
      },
    });
    renderRoute("/projects/p1/submissions/s1", {
      handlers: handlers({ ...pending, policy: "agent" }, task),
    });

    expect(
      await screen.findByText(
        /needs an independent agent reviewer: an agent other than the producer/,
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Independent agent review")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Approve" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Request changes" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Withdraw" })).toBeInTheDocument();
  });

  it("explains a submission an agent is reviewing", async () => {
    const task = reviewable({
      eligibility: {
        can_plan: false,
        can_execute: false,
        can_review: false,
        reasons: [{ code: "claimed", resource_id: "c1", message: "claimed" }],
        allowed_actions: [],
      },
    });
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers(pending, task) });

    expect(
      await screen.findByText("An agent is reviewing this submission now."),
    ).toBeInTheDocument();
  });

  it("withdraws with a reason", async () => {
    const user = userEvent.setup();
    const withdraw = captureCommand("withdraw", () =>
      HttpResponse.json({ ...pending, status: "withdrawn" }),
    );
    renderRoute("/projects/p1/submissions/s1", { handlers: [withdraw.handler, ...handlers()] });

    await user.click(await screen.findByRole("button", { name: "Withdraw" }));
    const form = await dialog();
    await user.type(within(form).getByRole("textbox"), "Wrong task");
    await user.click(within(form).getByRole("button", { name: "Withdraw" }));

    await waitFor(() => expect(withdraw.calls).toHaveLength(1));
    expect(withdraw.calls[0]).toMatchObject({ body: { reason: "Wrong task" }, ifMatch: '"3"' });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it.each([
    [412, "precondition_failed", "This submission changed since you opened it."],
    [409, "submission_superseded", "A newer submission replaced this one"],
    [403, "forbidden", "Your account can't decide submissions under this review policy."],
    [409, "invalid_state", "Not reviewable"],
  ])("explains a %i %s refusal", async (status, code, message) => {
    const user = userEvent.setup();
    const approve = captureCommand("reviews", () =>
      problemResponse(status, code, { title: "Refused", detail: "Not reviewable" }),
    );
    renderRoute("/projects/p1/submissions/s1", { handlers: [approve.handler, ...handlers()] });

    await user.click(await screen.findByRole("button", { name: "Approve" }));
    const form = await dialog();
    await user.click(within(form).getByRole("button", { name: "Approve" }));

    expect(await within(form).findByRole("alert")).toHaveTextContent(message);
  });

  it("a stale revision makes the next attempt a new intent", async () => {
    const user = userEvent.setup();
    const approve = captureCommand("reviews", () => problemResponse(412, "precondition_failed"));
    renderRoute("/projects/p1/submissions/s1", { handlers: [approve.handler, ...handlers()] });

    await user.click(await screen.findByRole("button", { name: "Approve" }));
    const form = await dialog();
    await user.click(within(form).getByRole("button", { name: "Approve" }));
    await within(form).findByRole("alert");
    await user.click(within(form).getByRole("button", { name: "Approve" }));

    await waitFor(() => expect(approve.calls).toHaveLength(2));
    expect(approve.calls[1]!.key).not.toBe(approve.calls[0]!.key);
  });

  it("cancel closes the dialog and returns focus to its button", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers() });

    const open = await screen.findByRole("button", { name: "Request changes" });
    await user.click(open);
    await user.keyboard("{Escape}");

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(open).toHaveFocus();
  });

  it("a decided submission shows its reviews and no actions", async () => {
    const decided = { ...pending, status: "rejected" as const };
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        reviewListHandler([
          makeReview({
            submission_id: "s1",
            actor_id: "o1",
            decision: "reject",
            reason: "Add tests",
          }),
        ]),
        ...handlers(decided),
      ],
    });

    expect(
      await screen.findByText(/Changes were requested on this submission/),
    ).toBeInTheDocument();
    expect(await screen.findByText(/^Changes requested by Jo \(you\)/)).toBeInTheDocument();
    expect(screen.getByText("Add tests")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Withdraw" })).not.toBeInTheDocument();
  });

  it("compares with the last rejected submission", async () => {
    const earlier = new Date(Date.now() - 60_000).toISOString();
    const notes = makeDocument({ id: "d2", kind: "finding", title: "Parser notes" });
    const n1 = makeDocumentRevision({ id: "n1", document_id: "d2", number: 1, body: "Notes" });
    const prior = makeSubmission({
      id: "s0",
      task_id: "t1",
      kind: "plan",
      status: "rejected",
      created_at: earlier,
      document_revision_ids: ["r1"],
    });
    const current = { ...pending, document_revision_ids: ["r2", "n1"] };
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        submissionListHandler([current, prior]),
        reviewListHandler([
          makeReview({ submission_id: "s0", decision: "reject", reason: "Missing tests" }),
        ]),
        documentHandler(notes),
        ...revisionHandlers([n1]),
        ...handlers(current),
      ],
    });

    const section = await screen.findByRole("region", {
      name: "What changed since the last request for changes",
    });
    expect(await within(section).findByText("Missing tests")).toBeInTheDocument();
    expect(within(section).getByRole("link", { name: "Open that submission" })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s0",
    );
    expect(await within(section).findByText("Revision 1 → revision 2")).toBeInTheDocument();
    const added = section.querySelector("ins");
    expect(added).toHaveTextContent("Added: Test it");
    expect(section.querySelector("del")).toBeNull();
    expect(within(section).getByText("Revision 1 is new in this submission.")).toBeInTheDocument();
    expect(
      await within(section).findByRole("heading", { name: "Parser notes" }),
    ).toBeInTheDocument();
  });

  it("marks removed lines, dropped documents and unchanged revisions", async () => {
    const notes = makeDocument({ id: "d2", kind: "finding", title: "Parser notes" });
    const n1 = makeDocumentRevision({ id: "n1", document_id: "d2", number: 1, body: "Notes" });
    const extra = makeDocument({ id: "d3", kind: "handoff", title: "Old handoff" });
    const h1 = makeDocumentRevision({ id: "h1", document_id: "d3", number: 1, body: "Bye" });
    const later = makeSubmission({
      id: "s0",
      task_id: "t1",
      kind: "plan",
      status: "rejected",
      created_at: new Date(Date.now() + 60_000).toISOString(),
    });
    const prior = makeSubmission({
      id: "sp",
      task_id: "t1",
      kind: "plan",
      status: "rejected",
      created_at: new Date(Date.now() - 60_000).toISOString(),
      document_revision_ids: ["r2", "n1", "h1"],
    });
    const current = { ...pending, document_revision_ids: ["r1", "n1"] };
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        submissionListHandler([later, current, prior]),
        documentHandler(notes),
        documentHandler(extra),
        ...revisionHandlers([n1, h1]),
        ...handlers(current),
      ],
    });

    const section = await screen.findByRole("region", {
      name: "What changed since the last request for changes",
    });
    // A rejection after this submission is not "earlier"; the comparison skips it.
    expect(within(section).getByRole("link", { name: "Open that submission" })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/sp",
    );
    expect(await within(section).findByText("Revision 2 → revision 1")).toBeInTheDocument();
    expect(section.querySelector("del")).toHaveTextContent("Removed: Test it");
    expect(section.querySelector("ins")).toBeNull();
    expect(
      within(section).getByText("Revision 1 is unchanged: the same revision was submitted again."),
    ).toBeInTheDocument();
    expect(
      within(section).getByText("Revision 1 is no longer included in this submission."),
    ).toBeInTheDocument();
    expect(
      await within(section).findByRole("heading", { name: "Old handoff" }),
    ).toBeInTheDocument();
  });

  it("reports reviews that fail to load", async () => {
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions/s1/reviews", () =>
          problemResponse(500, "internal", { title: "Reviews unavailable" }),
        ),
        ...handlers(),
      ],
    });

    const section = await screen.findByRole("region", { name: "Reviews" });
    expect(await within(section).findByText("Reviews unavailable")).toBeInTheDocument();
  });

  it("has no comparison for a first submission", async () => {
    renderRoute("/projects/p1/submissions/s1", { handlers: handlers() });

    await screen.findByText(/Step one Test it/);
    expect(
      screen.queryByRole("region", { name: "What changed since the last request for changes" }),
    ).not.toBeInTheDocument();
  });

  it("reports a missing submission", async () => {
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions/s1", () =>
          problemResponse(404, "not_found", { detail: "Submission not found" }),
        ),
        ...handlers(),
      ],
    });

    expect(await screen.findByText("Submission not found")).toBeInTheDocument();
  });

  it("reports a cited revision that fails to load", async () => {
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/document-revisions/r2", () =>
          problemResponse(500, "internal", { title: "Revision unavailable" }),
        ),
        ...handlers(),
      ],
    });

    expect(await screen.findByText("Revision unavailable")).toBeInTheDocument();
  });
});
