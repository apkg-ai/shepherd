import { http } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { makeActor, makeEvent, makeProject } from "../../test/fixtures";
import {
  agentListHandler,
  pagedListHandler,
  problemResponse,
  projectHandler,
  sessionHandler,
} from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const owner = makeActor({ id: "o1", kind: "human", label: "Ada" });
const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const TASK = "33333333-3333-4333-8333-333333333333";
const HISTORY = "*/api/v1/projects/:projectId/history";

const events = [
  makeEvent({
    type: "task.changed",
    project_id: "p1",
    action: "blockTask",
    actor_id: "o1",
    resource_id: TASK,
    reason: "Waiting on the art pass",
  }),
  makeEvent({
    type: "claim.changed",
    project_id: "p1",
    action: "system.expire",
    actor_id: "a1",
    affected_ids: [TASK],
  }),
  makeEvent({ type: "dependency.changed", project_id: "p1", action: "futureAction" }),
];

const base = [sessionHandler({ actor: owner }), projectHandler(project), agentListHandler([agent])];

describe("HistoryScreen", () => {
  it("lists each change with who made it, why, and where it happened", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [...base, pagedListHandler(HISTORY, events)],
    });

    const list = await screen.findByRole("list", { name: "Changes" });
    const [blocked, expired, unknown] = within(list).getAllByRole("listitem");
    expect(blocked).toHaveTextContent("Task blocked");
    expect(blocked).toHaveTextContent("Ada (you)");
    expect(blocked).toHaveTextContent("Waiting on the art pass");
    expect(within(blocked!).getByRole("link", { name: "Open task" })).toHaveAttribute(
      "href",
      `/projects/p1/tasks/${TASK}`,
    );
    expect(expired).toHaveTextContent("Claim expired");
    expect(expired).toHaveTextContent("Shepherd (automatic)");
    expect(expired).not.toHaveTextContent("builder");
    expect(unknown).toHaveTextContent("futureAction");
    expect(within(unknown!).queryByRole("link")).not.toBeInTheDocument();
  });

  it("names agents by their label", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [
        ...base,
        pagedListHandler(HISTORY, [
          makeEvent({
            type: "claim.changed",
            project_id: "p1",
            action: "claimTask",
            actor_id: "a1",
          }),
        ]),
      ],
    });

    expect(await screen.findByText(/builder \(agent\)/)).toBeInTheDocument();
  });

  it("loads older changes on request", async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 3 }, (_, i) =>
      makeEvent({ type: "goal.changed", project_id: "p1", action: "updateGoal", reason: `r${i}` }),
    );
    renderRoute("/projects/p1/history", {
      handlers: [...base, pagedListHandler(HISTORY, many, 2)],
    });

    const list = await screen.findByRole("list", { name: "Changes" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(2);
    await user.click(screen.getByRole("button", { name: "Load more" }));
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(3));
  });

  it("says when nothing has happened yet", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [...base, pagedListHandler(HISTORY, [])],
    });

    expect(await screen.findByText("No changes recorded yet.")).toBeInTheDocument();
  });

  it("offers a retry when history cannot load", async () => {
    renderRoute("/projects/p1/history", {
      handlers: [...base, http.get(HISTORY, () => problemResponse(500, "internal"))],
    });

    expect(await screen.findByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});
