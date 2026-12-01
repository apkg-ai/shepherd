import { http, HttpResponse } from "msw";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Epic } from "../../api/generated/model/epic";
import type { Task } from "../../api/generated/model/task";
import {
  agentListHandler,
  problemResponse,
  projectHandler,
  sessionHandler,
  submissionListHandler,
  taskHandler,
} from "../../test/msw";
import {
  makeActor,
  makeEpic,
  makePage,
  makeProject,
  makeSubmission,
  makeTask,
} from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const minutesAgo = (n: number) => new Date(Date.now() - n * 60_000).toISOString();
const older = makeTask({ id: "t1", project_id: "p1", title: "Older task" });
const newer = makeTask({ id: "t2", project_id: "p1", title: "Newer task" });
const agentTask = makeTask({ id: "t3", project_id: "p1", title: "Agent task" });
const submissions = [
  makeSubmission({
    id: "s2",
    task_id: "t2",
    kind: "plan",
    producer_id: "a1",
    created_at: minutesAgo(1),
  }),
  makeSubmission({
    id: "s1",
    task_id: "t1",
    kind: "plan",
    producer_id: "a1",
    created_at: minutesAgo(9),
  }),
  makeSubmission({
    id: "s3",
    task_id: "t3",
    kind: "plan",
    policy: "agent",
    created_at: minutesAgo(5),
  }),
  makeSubmission({ id: "s4", task_id: "t1", kind: "work", created_at: minutesAgo(3) }),
];

/** A list that honours the `status` filter, as the proposal queries rely on it. */
function statusListHandler(path: string, items: (Epic | Task)[]) {
  return http.get(`*/api/v1/projects/:projectId/${path}`, ({ request }) => {
    const status = new URL(request.url).searchParams.get("status");
    return HttpResponse.json(makePage(items.filter((item) => !status || item.status === status)));
  });
}

const handlers = [
  sessionHandler(),
  agentListHandler([agent]),
  projectHandler(makeProject({ id: "p1", name: "Shepherd" })),
  submissionListHandler(submissions),
  taskHandler(older),
  taskHandler(newer),
  taskHandler(agentTask),
  statusListHandler("epics", [
    makeEpic({ id: "e1", project_id: "p1", title: "Proposed epic", status: "proposed" }),
    makeEpic({ id: "e2", project_id: "p1", title: "Open epic", status: "open" }),
  ]),
  statusListHandler("tasks", [
    makeTask({ id: "t8", project_id: "p1", title: "Proposed task", status: "proposed" }),
    older,
  ]),
];

const panel = () => screen.findByRole("tabpanel");
const TITLES = ["Older task", "Newer task", "Agent task"];
const cardTitles = (container: HTMLElement) =>
  within(container)
    .getAllByRole("link")
    .map((link) => TITLES.find((title) => link.textContent?.includes(title)));

describe("ReviewQueueScreen", () => {
  it("opens on proposals, listing proposed epics and tasks", async () => {
    renderRoute("/projects/p1/review", { handlers });

    expect(await screen.findByRole("tab", { name: "Proposals" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    const content = await panel();
    expect(await within(content).findByRole("link", { name: /Proposed epic/ })).toHaveAttribute(
      "href",
      "/projects/p1/epics/e1",
    );
    expect(within(content).getByRole("link", { name: /Proposed task/ })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t8",
    );
    expect(within(content).queryByText("Open epic")).not.toBeInTheDocument();
    expect(within(content).queryByText("Older task")).not.toBeInTheDocument();
  });

  it("lists pending plans oldest first for human review by default", async () => {
    renderRoute("/projects/p1/review?tab=plans", { handlers });

    const content = await panel();
    await within(content).findByRole("link", { name: /Older task/ });
    await within(content).findByRole("link", { name: /Newer task/ });
    expect(cardTitles(content)).toEqual(["Older task", "Newer task"]);
    expect(within(content).getByRole("link", { name: /Older task/ })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s1",
    );
    expect(await within(content).findAllByText(/Submitted by builder \(agent\)/)).toHaveLength(2);
    expect(screen.getByLabelText("Review policy")).toHaveValue("human");
  });

  it("agent-policy items are read-only and say who may review them", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/review?tab=plans", { handlers });

    await user.selectOptions(await screen.findByLabelText("Review policy"), "agent");

    const content = await panel();
    const card = await within(content).findByRole("link", { name: /Agent task/ });
    expect(card).toHaveTextContent("Agent review");
    expect(card).toHaveTextContent("Needs an independent agent reviewer");
    expect(within(content).queryByRole("button")).not.toBeInTheDocument();
    expect(router.state.location.search).toBe("?tab=plans&policy=agent");
  });

  it("shows every policy together, still oldest first", async () => {
    renderRoute("/projects/p1/review?tab=plans&policy=all", { handlers });

    const content = await panel();
    await within(content).findByRole("link", { name: /Agent task/ });
    await within(content).findByRole("link", { name: /Newer task/ });
    expect(cardTitles(content)).toEqual(["Older task", "Agent task", "Newer task"]);
  });

  it("switches to work with the keyboard and keeps the choice in the URL", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/projects/p1/review?tab=plans", { handlers });

    await user.click(await screen.findByRole("tab", { name: "Plans" }));
    await user.keyboard("{ArrowRight}");

    expect(screen.getByRole("tab", { name: "Work" })).toHaveFocus();
    const content = await panel();
    expect(await within(content).findByRole("link", { name: /Older task/ })).toHaveAttribute(
      "href",
      "/projects/p1/submissions/s4",
    );
    expect(router.state.location.search).toBe("?tab=work");
  });

  it("ignores unknown tab and policy values", async () => {
    renderRoute("/projects/p1/review?tab=bogus&policy=bogus", { handlers });

    expect(await screen.findByRole("tab", { name: "Proposals" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("says when nothing awaits review", async () => {
    renderRoute("/projects/p1/review?tab=work&policy=agent", { handlers });

    expect(await screen.findByText("No work awaiting review")).toBeInTheDocument();
  });

  it("says when nothing is proposed", async () => {
    renderRoute("/projects/p1/review", {
      handlers: [statusListHandler("epics", []), statusListHandler("tasks", []), ...handlers],
    });

    expect(await screen.findByText("No proposals awaiting review")).toBeInTheDocument();
  });

  it("caps a very long queue at its oldest submissions", async () => {
    // Newest first, as the API lists them: q0 is the newest, q1000 the oldest.
    const many = Array.from({ length: 1001 }, (_, i) =>
      makeSubmission({ id: `q${i}`, task_id: "t1", kind: "work", created_at: minutesAgo(i) }),
    );
    renderRoute("/projects/p1/review?tab=work", {
      handlers: [submissionListHandler(many, 200), ...handlers],
    });

    expect(
      await screen.findByText("Showing the oldest 1000 pending submissions."),
    ).toBeInTheDocument();
    const links = within(await panel()).getAllByRole("link");
    expect(links).toHaveLength(1000);
    expect(links[0]).toHaveAttribute("href", "/projects/p1/submissions/q1000");
    expect(links.at(-1)).toHaveAttribute("href", "/projects/p1/submissions/q1");
  });

  it("says when a task title cannot load instead of loading forever", async () => {
    renderRoute("/projects/p1/review?tab=work", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/tasks/t1", () =>
          problemResponse(500, "internal", { title: "Down" }),
        ),
        ...handlers,
      ],
    });

    expect(await screen.findByText("Task details could not be loaded")).toBeInTheDocument();
    expect(screen.queryByText("Loading task…")).not.toBeInTheDocument();
  });

  it("reports a queue that fails to load", async () => {
    renderRoute("/projects/p1/review?tab=plans", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/submissions", () =>
          problemResponse(500, "internal", { title: "Queue unavailable" }),
        ),
        ...handlers,
      ],
    });

    expect(await screen.findByText("Queue unavailable")).toBeInTheDocument();
  });

  it("reports proposals that fail to load", async () => {
    renderRoute("/projects/p1/review", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/tasks", () =>
          problemResponse(500, "internal", { title: "Tasks unavailable" }),
        ),
        ...handlers,
      ],
    });

    expect(await screen.findByText("Tasks unavailable")).toBeInTheDocument();
  });
});
