import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router";
import { http, HttpResponse } from "msw";
import { getListEpicLearningsQueryKey } from "../../api/generated/sessions/sessions";
import { server } from "../../test/msw";
import { makePage, makeReview, makeSubmission, makeTask } from "../../test/fixtures";
import { createQueryClient } from "../../lib/queryClient";
import { ReviewActions } from "./ReviewActions";
import "../../i18n";

const task = makeTask({
  id: "t1",
  project_id: "p1",
  epic_id: "e1",
  eligibility: {
    can_plan: false,
    can_execute: false,
    can_review: true,
    reasons: [],
    allowed_actions: ["reviewSubmission"],
  },
});
const submission = makeSubmission({
  id: "s1",
  task_id: "t1",
  kind: "work",
  status: "pending",
  revision: 3,
});

function renderActions() {
  const client = createQueryClient({ onMutationError: () => {} });
  client.setDefaultOptions({ queries: { retry: false }, mutations: { retry: false } });
  server.use(
    http.post("*/api/v1/projects/:projectId/submissions/s1/reviews", () =>
      HttpResponse.json(makeReview({ submission_id: "s1" }), { status: 201 }),
    ),
  );
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ReviewActions projectId="p1" submission={submission} task={task} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

describe("ReviewActions", () => {
  it("invalidates the task's epic learnings list on an approval", async () => {
    const user = userEvent.setup();
    const client = renderActions();
    const learningsKey = getListEpicLearningsQueryKey("p1", "e1");
    client.setQueryData(learningsKey, makePage([]));
    expect(client.getQueryState(learningsKey)?.isInvalidated).toBe(false);

    await user.click(screen.getByRole("button", { name: "Approve" }));
    const dialog = await screen.findByRole("dialog", { name: "Approve this submission" });
    await user.click(within(dialog).getByRole("button", { name: "Approve" }));

    await waitFor(() => expect(client.getQueryState(learningsKey)?.isInvalidated).toBe(true));
  });
});
