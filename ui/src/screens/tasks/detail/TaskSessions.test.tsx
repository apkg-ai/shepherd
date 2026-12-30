import { http } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  makeActor,
  makeDocument,
  makeDocumentRevision,
  makeEvent,
  makeProject,
  makeSession,
  makeTask,
} from "../../../test/fixtures";
import {
  agentListHandler,
  documentHandler,
  pagedListHandler,
  projectHandler,
  sessionHandler,
  taskHandler,
  taskSessionListHandler,
} from "../../../test/msw";
import { renderRoute } from "../../../test/test-utils";

const project = makeProject({ id: "p1" });
const task = makeTask({ id: "t1", project_id: "p1", title: "Implement targeting" });
const agent = makeActor({ id: "a1", kind: "agent", label: "builder" });
const spec = makeDocument({ id: "d1", title: "Spec" });
const cited = makeDocumentRevision({ id: "r1", document_id: "d1", number: 2 });

const failed = makeSession({
  task_id: "t1",
  actor_id: "a1",
  phase: "execute",
  outcome: "failed",
  summary: "Tried the new solver",
  failure_reason: "Tests did not pass",
  links: ["https://ci.example/run/1", "javascript:alert(1)"],
});
const planned = makeSession({
  task_id: "t1",
  actor_id: "a1",
  phase: "plan",
  summary: "Planned the work",
  document_revision_ids: ["r1"],
});

function setup(sessions = [failed, planned]) {
  const revisionRequests: string[] = [];
  const historyQueries: string[] = [];
  const handlers = [
    sessionHandler(),
    projectHandler(project),
    taskHandler(task),
    agentListHandler([agent]),
    taskSessionListHandler(sessions),
    documentHandler(spec),
    http.get("*/api/v1/projects/:projectId/document-revisions/:revisionId", ({ params }) => {
      revisionRequests.push(String(params.revisionId));
      return Response.json(cited);
    }),
    http.get("*/api/v1/projects/:projectId/history", ({ request }) => {
      historyQueries.push(new URL(request.url).search);
    }),
    pagedListHandler("*/api/v1/projects/:projectId/history", [
      makeEvent({
        type: "task.changed",
        project_id: "p1",
        action: "blockTask",
        reason: "Art pass",
      }),
    ]),
  ];
  renderRoute("/projects/p1/tasks/t1", { handlers });
  return { revisionRequests, historyQueries };
}

describe("TaskSessions", () => {
  it("shows each attempt newest first with its outcome, report and links", async () => {
    setup();

    const region = await screen.findByRole("region", { name: "Sessions" });
    await within(region).findByText("Planning");
    const sessions = within(region).getAllByRole("list")[0]!;
    const [first, second] = [...sessions.querySelectorAll<HTMLElement>(":scope > li")];
    expect(first).toHaveTextContent("Execution");
    expect(first).toHaveTextContent("Failed");
    expect(await within(first!).findByText(/builder \(agent\)/)).toBeInTheDocument();
    expect(first).toHaveTextContent("Tried the new solver");
    expect(first).toHaveTextContent("Why it failed: Tests did not pass");
    expect(within(first!).getByRole("link", { name: /ci\.example/ })).toHaveAttribute(
      "target",
      "_blank",
    );
    expect(within(first!).getByText("javascript:alert(1)").closest("a")).toBeNull();
    expect(second).toHaveTextContent("Planning");
    expect(second).toHaveTextContent("Succeeded");
  });

  it("loads cited revisions only when opened", async () => {
    const user = userEvent.setup();
    const { revisionRequests } = setup();

    const region = await screen.findByRole("region", { name: "Sessions" });
    const toggle = await within(region).findByText("1 cited document revision");
    expect(revisionRequests).toEqual([]);

    await user.click(toggle);

    expect(await within(region).findByRole("link", { name: "Spec, revision 2" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/d1?revision=r1",
    );
    expect(revisionRequests).toEqual(["r1"]);
  });

  it("says when no session has been reported", async () => {
    setup([]);

    const region = await screen.findByRole("region", { name: "Sessions" });
    expect(await within(region).findByText(/No sessions reported yet/)).toBeInTheDocument();
  });

  it("shows the task's own history in its timeline", async () => {
    const { historyQueries } = setup();

    const region = await screen.findByRole("region", { name: "Timeline" });
    expect(await within(region).findByText("Task blocked")).toBeInTheDocument();
    expect(within(region).getByText("Art pass")).toBeInTheDocument();
    await waitFor(() => expect(historyQueries).toContain("?resource_id=t1"));
  });

  it("shows the pull request link first when the session carries one", async () => {
    const withPr = makeSession({
      task_id: "t1",
      actor_id: "a1",
      phase: "execute",
      summary: "Shipped it",
      pull_request_url: "https://git.example/pr/42",
      links: ["https://ci.example/run/2"],
    });
    setup([withPr]);

    const region = await screen.findByRole("region", { name: "Sessions" });
    const item = (await within(region).findAllByRole("listitem"))[0]!;
    const prLink = within(item).getByRole("link", { name: /git\.example\/pr\/42/ });
    expect(prLink).toHaveAttribute("href", "https://git.example/pr/42");
    expect(within(item).getByText(/Pull request:/)).toBeInTheDocument();
    // The PR link precedes the summary and the other links.
    const html = item.innerHTML;
    expect(html.indexOf("git.example/pr/42")).toBeLessThan(html.indexOf("Shipped it"));
    expect(html.indexOf("git.example/pr/42")).toBeLessThan(html.indexOf("ci.example/run/2"));
  });

  it("shows the client session line only when the report carried one", async () => {
    const withClient = makeSession({
      task_id: "t1",
      actor_id: "a1",
      phase: "execute",
      summary: "Shipped it",
      client: "vibe",
      client_session_id: "01994a00-0000-7000-8000-000000000001",
    });
    const without = makeSession({
      task_id: "t1",
      actor_id: "a1",
      phase: "plan",
      summary: "Planned the work",
    });
    setup([withClient, without]);

    const region = await screen.findByRole("region", { name: "Sessions" });
    await within(region).findByText("Shipped it");
    const list = within(region).getAllByRole("list")[0]!;
    const [first, second] = [...list.querySelectorAll<HTMLElement>(":scope > li")];
    expect(
      within(first!).getByText(/Client session: vibe · 01994a00-0000-7000-8000-000000000001/),
    ).toBeInTheDocument();
    expect(within(second!).queryByText(/Client session:/)).toBeNull();
  });

  it("renders a session's learnings as Markdown", async () => {
    const withLearnings = makeSession({
      task_id: "t1",
      actor_id: "a1",
      phase: "execute",
      summary: "Shipped it",
      learnings: "Keep **retries** idempotent.",
    });
    setup([withLearnings]);

    const region = await screen.findByRole("region", { name: "Sessions" });
    const item = (await within(region).findAllByRole("listitem"))[0]!;
    expect(await within(item).findByText("Learnings")).toBeInTheDocument();
    expect(within(item).getByText("retries").tagName).toBe("STRONG");
  });

  it("renders no learnings block for a session that reported none", async () => {
    setup([planned]);

    const region = await screen.findByRole("region", { name: "Sessions" });
    const item = (await within(region).findAllByRole("listitem"))[0]!;
    await within(item).findByText("Planned the work");
    expect(within(item).queryByText("Learnings")).not.toBeInTheDocument();
  });
});
