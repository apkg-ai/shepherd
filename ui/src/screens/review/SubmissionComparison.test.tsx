import { http, HttpResponse } from "msw";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Submission } from "../../api/generated/model/submission";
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
  makeSubmission,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const plan = makeDocument({ id: "d1", kind: "plan", title: "Parser plan" });
const notes = makeDocument({ id: "d2", kind: "finding", title: "Parser notes" });
const r1 = makeDocumentRevision({ id: "r1", document_id: "d1", number: 1, body: "One" });
const r2 = makeDocumentRevision({ id: "r2", document_id: "d1", number: 2, body: "One\nTwo" });
const r3 = makeDocumentRevision({ id: "r3", document_id: "d1", number: 3, body: "Three" });
const n1 = makeDocumentRevision({ id: "n1", document_id: "d2", number: 1, body: "Notes" });
const prior = makeSubmission({
  id: "s0",
  task_id: "t1",
  kind: "plan",
  status: "rejected",
  created_at: new Date(Date.now() - 60_000).toISOString(),
  document_revision_ids: ["r1"],
});
const current = makeSubmission({
  id: "s1",
  task_id: "t1",
  kind: "plan",
  document_revision_ids: ["r2"],
});
const rejection = makeReview({ submission_id: "s0", decision: "reject", reason: "Missing tests" });
const COMPARE = "What changed since the last request for changes";

const handlers = (submission: Submission = current) => [
  sessionHandler({ actor: makeActor() }),
  agentListHandler([]),
  projectHandler(makeProject({ id: "p1" })),
  submissionHandler(submission),
  submissionListHandler([submission, prior]),
  reviewListHandler([rejection]),
  taskHandler(makeTask({ id: "t1", project_id: "p1" })),
  taskSessionListHandler([]),
  documentHandler(plan),
  documentHandler(notes),
  ...revisionHandlers([r1, r2, r3, n1]),
];

describe("SubmissionComparison", () => {
  it("keeps every revision of a document cited twice", async () => {
    renderRoute("/projects/p1/submissions/s1", {
      handlers: handlers({ ...current, document_revision_ids: ["r3", "r2"] }),
    });

    const section = await screen.findByRole("region", { name: COMPARE });
    expect(await within(section).findByText("Revision 1 → revision 2")).toBeInTheDocument();
    expect(within(section).getByText("Revision 3 is new in this submission.")).toBeInTheDocument();
    expect(within(section).getAllByRole("heading", { name: "Parser plan" })).toHaveLength(1);
  });

  it("shows a rejection reason that fails to load, with a retry", async () => {
    let fail = true;
    const user = userEvent.setup();
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions/s0/reviews", () =>
          fail
            ? problemResponse(500, "internal", { title: "Reviews unavailable" })
            : HttpResponse.json({ items: [rejection] }),
        ),
        ...handlers(),
      ],
    });

    const section = await screen.findByRole("region", { name: COMPARE });
    expect(await within(section).findByText("Reviews unavailable")).toBeInTheDocument();
    fail = false;
    await user.click(within(section).getByRole("button", { name: "Retry" }));
    expect(await within(section).findByText("Missing tests")).toBeInTheDocument();
  });

  it("says when a document title cannot load instead of calling it untitled", async () => {
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents/d2", () =>
          problemResponse(500, "internal", { title: "Down" }),
        ),
        ...handlers({ ...current, document_revision_ids: ["r2", "n1"] }),
      ],
    });

    const section = await screen.findByRole("region", { name: COMPARE });
    expect(
      await within(section).findByRole("heading", { name: "Document title could not be loaded" }),
    ).toBeInTheDocument();
    expect(within(section).getByRole("heading", { name: "Parser plan" })).toBeInTheDocument();
  });

  it("keeps a cited revision that fails to load inside the list, with a retry", async () => {
    let fail = true;
    const user = userEvent.setup();
    renderRoute("/projects/p1/submissions/s1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/document-revisions/n1", () =>
          fail
            ? problemResponse(500, "internal", { title: "Revision unavailable" })
            : HttpResponse.json(n1),
        ),
        ...handlers({ ...current, status: "accepted", document_revision_ids: ["r2", "n1"] }),
      ],
    });

    const documents = await screen.findByRole("region", { name: "Submitted documents" });
    const list = within(documents).getByRole("list");
    const alert = await within(list).findByRole("alert");
    expect(alert).toHaveTextContent("Revision unavailable");
    expect(alert.closest("li")?.parentElement).toBe(list);
    fail = false;
    await user.click(within(alert).getByRole("button", { name: "Retry" }));
    expect(await within(list).findByRole("heading", { name: "Parser notes" })).toBeInTheDocument();
    expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  });
});
