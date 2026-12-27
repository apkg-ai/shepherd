import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { describe, expect, it, beforeEach } from "vitest";
import { MemoryRouter } from "react-router";
import { I18nextProvider } from "react-i18next";
import i18next from "i18next";
import { EligibilityPanel } from "./EligibilityPanel";
import type { Eligibility } from "../api/generated/model/eligibility";
import { makeActor, makeClaim } from "../test/fixtures";
import { agentListHandler, server, sessionHandler } from "../test/msw";

// Reuse the app's configured i18next instance
import "../i18n";

const builder = makeActor({ id: "a1", kind: "agent", label: "builder" });

function wrap(ui: React.ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <I18nextProvider i18n={i18next}>
        <MemoryRouter>{ui}</MemoryRouter>
      </I18nextProvider>
    </QueryClientProvider>,
  );
}

const baseEligibility: Eligibility = {
  can_plan: false,
  can_execute: false,
  can_review: false,
  reasons: [],
  allowed_actions: [],
};

beforeEach(() => {
  server.use(sessionHandler(), agentListHandler([builder]));
});

describe("EligibilityPanel", () => {
  it("states in plain words what a task can claim now", () => {
    wrap(
      <EligibilityPanel
        kind="task"
        eligibility={{ ...baseEligibility, can_plan: true }}
        projectId="p1"
      />,
    );
    expect(screen.getByText("Planning can be claimed now.")).toBeInTheDocument();

    wrap(
      <EligibilityPanel
        kind="task"
        eligibility={{ ...baseEligibility, can_execute: true }}
        projectId="p1"
      />,
    );
    expect(screen.getByText("Execution can be claimed now.")).toBeInTheDocument();
  });

  it("joins one sentence per true flag, in order", () => {
    wrap(
      <EligibilityPanel
        kind="task"
        eligibility={{ ...baseEligibility, can_plan: true, can_execute: true }}
        projectId="p1"
      />,
    );
    expect(
      screen.getByText("Planning can be claimed now. Execution can be claimed now."),
    ).toBeInTheDocument();
  });

  it("states a review decision in plain words", () => {
    wrap(
      <EligibilityPanel
        kind="task"
        eligibility={{ ...baseEligibility, can_review: true }}
        projectId="p1"
      />,
    );
    expect(screen.getByText("A review decision can be made now.")).toBeInTheDocument();
  });

  it("keeps the flag order when planning and review are both open", () => {
    wrap(
      <EligibilityPanel
        kind="task"
        eligibility={{ ...baseEligibility, can_plan: true, can_review: true }}
        projectId="p1"
      />,
    );
    expect(
      screen.getByText("Planning can be claimed now. A review decision can be made now."),
    ).toBeInTheDocument();
  });

  it("says when nothing can be claimed on a task", () => {
    wrap(<EligibilityPanel kind="task" eligibility={baseEligibility} projectId="p1" />);
    expect(screen.getByText("Nothing can be claimed right now.")).toBeInTheDocument();
  });

  it("names who holds the claim and drops the claimed reason", async () => {
    const claim = makeClaim({
      task_id: "t1",
      actor_id: builder.id,
      phase: "execute",
      expires_at: "2026-11-29T10:05:00Z",
    });
    wrap(
      <EligibilityPanel
        kind="task"
        claim={claim}
        eligibility={{
          ...baseEligibility,
          reasons: [
            { code: "claimed", resource_id: claim.id, message: "Task is claimed" },
            { code: "task_prerequisite", resource_id: "t2", message: "Blocked by task A" },
          ],
        }}
        projectId="p1"
        subjectId="t1"
      />,
    );

    expect(
      await screen.findByText(/Claimed by builder \(agent\) for execution until/),
    ).toBeInTheDocument();
    expect(screen.queryByText("Task is claimed")).not.toBeInTheDocument();
    expect(screen.getByText("Blocked by task A")).toBeInTheDocument();
  });

  it("describes an epic's flags in the epic's own words", () => {
    wrap(
      <EligibilityPanel
        kind="epic"
        eligibility={{ ...baseEligibility, can_execute: true }}
        projectId="p1"
      />,
    );
    expect(
      screen.getByText("Open for work: this epic's prerequisites are done."),
    ).toBeInTheDocument();

    wrap(
      <EligibilityPanel
        kind="epic"
        eligibility={{ ...baseEligibility, can_plan: true }}
        projectId="p1"
      />,
    );
    expect(
      screen.getByText("Open for planning: execution waits for the epic prerequisites below."),
    ).toBeInTheDocument();

    wrap(<EligibilityPanel kind="epic" eligibility={baseEligibility} projectId="p1" />);
    expect(screen.getByText("No new work can start in this epic right now.")).toBeInTheDocument();
  });

  it("prefers the work sentence when both epic flags are true", () => {
    wrap(
      <EligibilityPanel
        kind="epic"
        eligibility={{ ...baseEligibility, can_plan: true, can_execute: true }}
        projectId="p1"
      />,
    );
    expect(
      screen.getByText("Open for work: this epic's prerequisites are done."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Open for planning/)).not.toBeInTheDocument();
  });

  it("never shows the old flag text or a no-blockers line", () => {
    wrap(
      <EligibilityPanel
        kind="task"
        eligibility={{ ...baseEligibility, can_plan: true, can_execute: true, can_review: true }}
        projectId="p1"
      />,
    );
    expect(screen.queryByText(/Can plan/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Can execute/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Can review/)).not.toBeInTheDocument();
    expect(screen.queryByText("No blockers")).not.toBeInTheDocument();
  });

  it("renders multiple gate reasons with links", () => {
    const eligibility: Eligibility = {
      ...baseEligibility,
      reasons: [
        { code: "task_prerequisite", resource_id: "t1", message: "Blocked by task A" },
        { code: "epic_block", resource_id: "e1", message: "Epic is blocked" },
        { code: "wrong_phase", resource_id: "s2", message: "Wrong phase" },
        { code: "claimed", resource_id: "c1", message: "Task is claimed" },
        { code: "reviewer_policy", resource_id: "s2", message: "Needs an agent" },
        { code: "plan_review_required", resource_id: "t9", message: "Plan awaits review" },
      ],
    };
    wrap(<EligibilityPanel kind="task" eligibility={eligibility} projectId="p1" subjectId="t9" />);

    expect(screen.getByText("Blocked by task A")).toBeInTheDocument();
    expect(screen.getByText("Epic is blocked")).toBeInTheDocument();
    expect(screen.getByText("Wrong phase")).toBeInTheDocument();

    // task_prerequisite and epic_block should be links
    expect(screen.getByRole("link", { name: "Blocked by task A" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t1",
    );
    expect(screen.getByRole("link", { name: "Epic is blocked" })).toHaveAttribute(
      "href",
      "/projects/p1/epics/e1",
    );

    expect(screen.getByRole("link", { name: "Wrong phase" })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s2",
    );
    expect(screen.getByRole("link", { name: "Needs an agent" })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s2",
    );
    // With nothing pending the review reason names the task itself: no link to itself.
    expect(screen.queryByRole("link", { name: "Plan awaits review" })).not.toBeInTheDocument();
    // Without a claim prop the claimed reason still shows, unlinked: a claim has no page.
    expect(screen.getByText("Task is claimed")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Task is claimed" })).not.toBeInTheDocument();
  });

  it("renders nothing but the headline when there are no reasons", () => {
    wrap(<EligibilityPanel kind="task" eligibility={baseEligibility} projectId="p1" />);
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
  });

  it("has accessible section label", () => {
    wrap(<EligibilityPanel kind="task" eligibility={baseEligibility} projectId="p1" />);
    expect(screen.getByRole("region", { name: "Eligibility" })).toBeInTheDocument();
  });

  it("bare hides the visible heading but keeps the region named", () => {
    wrap(<EligibilityPanel bare kind="task" eligibility={baseEligibility} projectId="p1" />);
    expect(screen.getByRole("region", { name: "Eligibility" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Eligibility" })).not.toBeInTheDocument();
  });
});
