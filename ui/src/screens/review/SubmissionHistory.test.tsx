import { http } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  agentListHandler,
  documentListHandler,
  epicHandler,
  problemResponse,
  projectHandler,
  reviewListHandler,
  sessionHandler,
  submissionListHandler,
  taskHandler,
  taskTypeListHandler,
} from "../../test/msw";
import {
  makeActor,
  makeEpic,
  makeProject,
  makeReview,
  makeSubmission,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const owner = makeActor({ id: "o1", label: "Jo" });
const agent = makeActor({ id: "a1", kind: "agent", label: "planner" });
const task = makeTask({ id: "t1", project_id: "p1", epic_id: "e1", planning_required: false });
const first = makeSubmission({
  id: "s1",
  task_id: "t1",
  kind: "plan",
  status: "rejected",
  producer_id: "a1",
});
const second = makeSubmission({
  id: "s2",
  task_id: "t1",
  kind: "plan",
  status: "accepted",
  producer_id: "a1",
});
const third = makeSubmission({
  id: "s3",
  task_id: "t1",
  kind: "work",
  status: "pending",
  producer_id: "a1",
});
const other = makeSubmission({ id: "sx", task_id: "t9" });
const reviews = [
  makeReview({ submission_id: "s1", actor_id: "o1", decision: "reject", reason: "Too vague" }),
  makeReview({ submission_id: "s2", actor_id: "o1", decision: "approve", reason: "" }),
];

const handlers = [
  sessionHandler({ actor: owner }),
  agentListHandler([agent]),
  projectHandler(makeProject({ id: "p1" })),
  epicHandler(makeEpic({ id: "e1", project_id: "p1", goal_id: "" })),
  taskHandler(task),
  taskTypeListHandler([]),
  documentListHandler([]),
  submissionListHandler([third, second, first, other]),
  reviewListHandler(reviews),
];

const history = () => screen.findByRole("region", { name: "Submissions and reviews" });

describe("SubmissionHistory", () => {
  it("submission history lists every submission with its decision", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers });

    const section = await history();
    const items = await within(section).findAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(within(items[0]!).getByRole("link", { name: "Work submission" })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s3",
    );
    expect(items[0]).toHaveTextContent("Pending review");
    await waitFor(() => expect(items[0]).toHaveTextContent(/Submitted by planner \(agent\)/));
    expect(items[1]).toHaveTextContent("Accepted");
    expect(await within(items[1]!).findByText(/^Approved by Jo \(you\)/)).toBeInTheDocument();
    expect(items[2]).toHaveTextContent("Changes requested");
    expect(
      await within(items[2]!).findByText(/^Changes requested by Jo \(you\)/),
    ).toBeInTheDocument();
    expect(within(items[2]!).getByText("Too vague")).toBeInTheDocument();
  });

  it("says when nothing has been submitted", async () => {
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [submissionListHandler([]), ...handlers],
    });

    const section = await history();
    expect(
      await within(section).findByText("Nothing has been submitted for review yet."),
    ).toBeInTheDocument();
  });

  it("pages through a long history", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [submissionListHandler([third, second, first], 2), ...handlers],
    });

    const section = await history();
    expect(await within(section).findAllByRole("listitem")).toHaveLength(2);
    await user.click(within(section).getByRole("button", { name: "Load more" }));
    expect(await within(section).findAllByRole("listitem")).toHaveLength(3);
  });

  it("a later page that fails keeps the loaded history", async () => {
    const user = userEvent.setup();
    const paged = submissionListHandler([third, second, first], 2);
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions", ({ request }) =>
          new URL(request.url).searchParams.get("cursor")
            ? problemResponse(500, "internal", { title: "Page unavailable" })
            : undefined,
        ),
        paged,
        ...handlers,
      ],
    });

    const section = await history();
    expect(await within(section).findAllByRole("listitem")).toHaveLength(2);
    await user.click(within(section).getByRole("button", { name: "Load more" }));
    expect(await within(section).findByText("Page unavailable")).toBeInTheDocument();
    expect(within(section).getAllByRole("listitem")).toHaveLength(2);
  });

  it("reports a history that fails to load", async () => {
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions", () =>
          problemResponse(500, "internal", { title: "History unavailable" }),
        ),
        ...handlers,
      ],
    });

    const section = await history();
    expect(await within(section).findByRole("alert")).toHaveTextContent("History unavailable");
  });

  it("reports reviews that fail to load", async () => {
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions/s1/reviews", () =>
          problemResponse(500, "internal", { title: "Reviews unavailable" }),
        ),
        ...handlers,
      ],
    });

    const section = await history();
    expect(await within(section).findByRole("alert")).toHaveTextContent("Reviews unavailable");
  });
});
