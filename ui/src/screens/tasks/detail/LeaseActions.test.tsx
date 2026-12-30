import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router";
import { http, HttpResponse } from "msw";
import { TaskActions } from "./TaskActions";
import { LeaseProvider } from "../../../components/LeaseProvider";
import { problemResponse, projectHandler, server } from "../../../test/msw";
import { makeDocument, makeDocumentRevision, makeProject, makeTask } from "../../../test/fixtures";
import { createQueryClient } from "../../../lib/queryClient";
import "../../../i18n";

const TOKEN = "lease-secret-7f3a";
const claimable = {
  can_plan: true,
  can_execute: false,
  can_review: false,
  reasons: [],
  allowed_actions: ["claimTask"],
};

function claimFixture(expiresAt: string) {
  return {
    id: "c1",
    task_id: "t1",
    actor_id: "a1",
    phase: "plan",
    status: "active",
    expires_at: expiresAt,
  };
}

function renderActions(onMutationError: (message: string) => void = () => {}) {
  const client = createQueryClient({ onMutationError });
  client.setDefaultOptions({ queries: { retry: false, gcTime: 0 }, mutations: { retry: false } });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <LeaseProvider>
          <TaskActions projectId="p1" taskId="t1" revision={1} eligibility={claimable} />
        </LeaseProvider>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

/** Claims planning and returns the headers each lease call carried. */
async function claim(user: ReturnType<typeof userEvent.setup>) {
  const calls: Array<{
    path: string;
    token: string | null;
    ifMatch: string | null;
    body: unknown;
  }> = [];
  const record = async (request: Request) => {
    calls.push({
      path: new URL(request.url).pathname,
      token: request.headers.get("x-lease-token"),
      ifMatch: request.headers.get("if-match"),
      body: await request.json(),
    });
  };
  server.use(
    projectHandler(makeProject({ id: "p1" })),
    http.get("/api/v1/projects/p1/tasks/t1", () =>
      HttpResponse.json(makeTask({ id: "t1", selected_plan_revision_ids: ["pr1"] })),
    ),
    http.get("/api/v1/projects/p1/document-revisions/pr1", () =>
      HttpResponse.json(makeDocumentRevision({ id: "pr1", document_id: "pd1", number: 2 })),
    ),
    http.get("/api/v1/projects/p1/documents/pd1", () =>
      HttpResponse.json(makeDocument({ id: "pd1", kind: "plan", title: "Targeting plan" })),
    ),
    http.post("/api/v1/projects/p1/tasks/t1/claims", () =>
      HttpResponse.json(
        { claim: claimFixture("2026-11-29T10:05:00Z"), lease_token: TOKEN, context: {} },
        { status: 201 },
      ),
    ),
    http.post("/api/v1/projects/p1/claims/c1/renew", async ({ request }) => {
      await record(request);
      return HttpResponse.json(claimFixture("2026-11-29T10:35:00Z"));
    }),
    http.post("/api/v1/projects/p1/claims/c1/release", async ({ request }) => {
      await record(request);
      return HttpResponse.json({ ...claimFixture("2026-11-29T10:05:00Z"), status: "released" });
    }),
    http.post("/api/v1/projects/p1/claims/c1/report", async ({ request }) => {
      await record(request);
      return HttpResponse.json({ id: "s1" }, { status: 201 });
    }),
  );
  await user.click(screen.getByRole("button", { name: "Claim planning" }));
  expect(await screen.findByText(/You hold the planning claim until/)).toBeInTheDocument();
  return calls;
}

describe("LeaseActions", () => {
  it("releases the claim with its lease token and forgets the lease", async () => {
    const user = userEvent.setup();
    renderActions();
    const calls = await claim(user);

    await user.click(screen.getByRole("button", { name: "Release" }));

    await waitFor(() => expect(screen.queryByText(/You hold/)).not.toBeInTheDocument());
    expect(calls).toEqual([
      { path: "/api/v1/projects/p1/claims/c1/release", token: TOKEN, ifMatch: null, body: {} },
    ]);
  });

  it("reports success with a summary and no failure reason", async () => {
    const user = userEvent.setup();
    renderActions();
    const calls = await claim(user);

    await user.click(screen.getByRole("button", { name: "Report success" }));
    const dialog = screen.getByRole("dialog", { name: "Report success" });
    expect(within(dialog).queryByLabelText("Failure reason")).not.toBeInTheDocument();
    expect(
      await within(dialog).findByText(
        "This report cites the selected plan: Targeting plan · revision 2.",
      ),
    ).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText("Summary"), "Plan drafted");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    await waitFor(() => expect(screen.queryByText(/You hold/)).not.toBeInTheDocument());
    expect(calls[0]).toMatchObject({ path: "/api/v1/projects/p1/claims/c1/report", token: TOKEN });
    expect(calls[0]!.body).toEqual({
      outcome: "succeeded",
      summary: "Plan drafted",
      document_revision_ids: ["pr1"],
      links: [],
    });
  });

  it("reports failure only once a reason is given", async () => {
    const user = userEvent.setup();
    renderActions();
    const calls = await claim(user);

    await user.click(screen.getByRole("button", { name: "Report failure" }));
    const dialog = screen.getByRole("dialog", { name: "Report failure" });
    await user.type(within(dialog).getByLabelText("Summary"), "Blocked upstream");
    expect(within(dialog).getByRole("button", { name: "Submit report" })).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Failure reason"), "API missing");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    await waitFor(() => expect(calls).toHaveLength(1));
    expect(calls[0]!.body).toMatchObject({ outcome: "failed", failure_reason: "API missing" });
  });

  it("shows a report validation error on its field and keeps the lease", async () => {
    const user = userEvent.setup();
    renderActions();
    await claim(user);
    server.use(
      http.post("/api/v1/projects/p1/claims/c1/report", () =>
        problemResponse(422, "validation_error", {
          errors: [{ field: "/summary", message: "must be at most 20000 characters" }],
        }),
      ),
    );

    await user.click(screen.getByRole("button", { name: "Report success" }));
    const dialog = screen.getByRole("dialog", { name: "Report success" });
    await user.type(within(dialog).getByLabelText("Summary"), "x");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    expect(await within(dialog).findByText("must be at most 20000 characters")).toBeInTheDocument();
    expect(screen.getByText(/You hold the planning claim/)).toBeInTheDocument();
  });

  it("shows a non-field report error in the dialog only, and cancelling keeps the lease", async () => {
    const user = userEvent.setup();
    const toasts: string[] = [];
    renderActions((message) => toasts.push(message));
    await claim(user);
    server.use(
      http.post("/api/v1/projects/p1/claims/c1/report", () =>
        problemResponse(409, "invalid_state", { detail: "select a plan first" }),
      ),
    );

    await user.click(screen.getByRole("button", { name: "Report success" }));
    const dialog = screen.getByRole("dialog", { name: "Report success" });
    await user.type(within(dialog).getByLabelText("Summary"), "x");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("select a plan first");
    expect(toasts).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByText(/You hold the planning claim/)).toBeInTheDocument();
  });

  it("a changed report after a recorded one explains it and closing ends the lease", async () => {
    const user = userEvent.setup();
    renderActions();
    await claim(user);
    const keys: (string | null)[] = [];
    let taskReads = 0;
    server.use(
      http.post("/api/v1/projects/p1/claims/c1/report", ({ request }) => {
        keys.push(request.headers.get("idempotency-key"));
        // The first report commits but its reply is lost; the edited retry reuses the key.
        return keys.length === 1
          ? problemResponse(500, "internal", { title: "Reply lost" })
          : problemResponse(409, "idempotency_conflict", { detail: "key reused" });
      }),
      http.get("/api/v1/projects/p1/tasks/t1", () => {
        taskReads++;
        return HttpResponse.json(makeTask({ id: "t1", selected_plan_revision_ids: ["pr1"] }));
      }),
    );

    await user.click(screen.getByRole("button", { name: "Report success" }));
    const dialog = screen.getByRole("dialog", { name: "Report success" });
    const summary = within(dialog).getByLabelText("Summary");
    await user.type(summary, "Planned");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Reply lost");
    const readsBefore = taskReads;

    await user.type(summary, " and more");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "An earlier attempt of this report was already recorded",
    );
    expect(keys).toHaveLength(2);
    expect(keys[1]).toBe(keys[0]);
    await waitFor(() => expect(taskReads).toBeGreaterThan(readsBefore));
    expect(screen.getByText(/You hold the planning claim/)).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByText(/You hold the planning claim/)).not.toBeInTheDocument();
  });

  it("renews the lease and shows the new expiry", async () => {
    const user = userEvent.setup();
    renderActions();
    const calls = await claim(user);
    const before = screen.getByText(/You hold the planning claim until/).textContent;

    await user.click(screen.getByRole("button", { name: "Renew" }));

    await waitFor(() =>
      expect(screen.getByText(/You hold the planning claim until/).textContent).not.toBe(before),
    );
    expect(calls[0]).toMatchObject({ path: "/api/v1/projects/p1/claims/c1/renew", token: TOKEN });
  });

  it("each successful renewal is its own intent, so the second is not replayed", async () => {
    const user = userEvent.setup();
    renderActions();
    await claim(user);
    const keys: (string | null)[] = [];
    server.use(
      http.post("/api/v1/projects/p1/claims/c1/renew", ({ request }) => {
        keys.push(request.headers.get("idempotency-key"));
        return HttpResponse.json(claimFixture("2026-11-29T10:35:00Z"));
      }),
    );

    const renew = screen.getByRole("button", { name: "Renew" });
    await user.click(renew);
    await waitFor(() => expect(keys).toHaveLength(1));
    await waitFor(() => expect(renew).toBeEnabled());
    await user.click(renew);
    await waitFor(() => expect(keys).toHaveLength(2));

    expect(keys[1]).not.toBe(keys[0]);
  });

  it("forgets a lease the server no longer accepts", async () => {
    const user = userEvent.setup();
    renderActions();
    await claim(user);
    server.use(
      http.post("/api/v1/projects/p1/claims/c1/renew", () =>
        problemResponse(409, "lease_invalid", { detail: "lease token is invalid" }),
      ),
    );

    await user.click(screen.getByRole("button", { name: "Renew" }));

    await waitFor(() => expect(screen.queryByText(/You hold/)).not.toBeInTheDocument());
  });

  it("keeps the token in memory only: storage never sees it and a reload forgets it", async () => {
    const user = userEvent.setup();
    const { unmount } = renderActions();
    await claim(user);

    const stored = JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage });
    expect(stored + document.cookie).not.toContain(TOKEN);

    unmount();
    renderActions();
    expect(screen.getByRole("button", { name: "Claim planning" })).toBeInTheDocument();
    expect(screen.queryByText(/You hold/)).not.toBeInTheDocument();
  });
});
