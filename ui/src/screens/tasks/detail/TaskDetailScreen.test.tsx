import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import {
  sessionHandler,
  projectHandler,
  problemResponse,
  taskTypeListHandler,
  server,
  documentListHandler,
  agentListHandler,
  claimListHandler,
} from "../../../test/msw";
import {
  makeProject,
  makeGoal,
  makeEpic,
  makeTask,
  makeTaskType,
  makeDocument,
  makeActor,
  makeClaim,
} from "../../../test/fixtures";
import { renderRoute } from "../../../test/test-utils";
import type { Claim } from "../../../api/generated/model/claim";

const project = makeProject({ id: "p1", name: "Space Game" });
const goal = makeGoal({ id: "g1", project_id: "p1", title: "Combat" });
const epic = makeEpic({
  id: "e1",
  project_id: "p1",
  goal_id: "g1",
  title: "Combat Rules",
});
const task = makeTask({
  id: "t1",
  project_id: "p1",
  epic_id: "e1",
  title: "Implement targeting",
  description: "Target selection logic",
  type_key: "code",
  status: "active",
  phase: "execution",
  planning_required: true,
  plan_review: "agent",
  work_review: "human",
  eligibility: {
    can_plan: false,
    can_execute: true,
    can_review: false,
    reasons: [
      {
        code: "task_prerequisite",
        resource_id: "t2",
        message: "Blocked by damage model",
      },
    ],
    allowed_actions: ["claimTask"],
  },
});

const baseHandlers = [
  sessionHandler(),
  agentListHandler([]),
  claimListHandler([]),
  projectHandler(project),
  http.get("/api/v1/projects/:projectId/goals/g1", () => HttpResponse.json(goal)),
  http.get("/api/v1/projects/:projectId/epics/e1", () => HttpResponse.json(epic)),
  http.get("/api/v1/projects/:projectId/tasks/t1", () => HttpResponse.json(task)),
  taskTypeListHandler([makeTaskType({ key: "code", label: "Code", project_id: "p1" })]),
];

describe("TaskDetailScreen", () => {
  it("renders task title", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    expect(await screen.findByRole("heading", { name: "Implement targeting" })).toBeInTheDocument();
  });

  it("shows status and phase badges", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    expect(await screen.findByText("Active")).toBeInTheDocument();
    expect(screen.getByText("Execution")).toBeInTheDocument();
  });

  it("shows task metadata", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    const metadata = await screen.findByRole("region", { name: "Task metadata" });
    expect(within(metadata).getByRole("heading", { name: "Details" })).toBeInTheDocument();
    // The registry label replaces the raw type key once task types load.
    await waitFor(() => expect(metadata).toHaveTextContent("Code"));
    expect(metadata).toHaveTextContent("Yes");
    expect(metadata).toHaveTextContent("Agent");
    expect(metadata).toHaveTextContent("Human");
  });

  it("shows eligibility panel with gate reasons", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    expect(await screen.findByText("Blocked by damage model")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Blocked by damage model" })).toHaveAttribute(
      "href",
      "/projects/p1/tasks/t2",
    );
  });

  it("names who holds the active claim in the eligibility region", async () => {
    const builder = makeActor({ id: "a1", kind: "agent", label: "builder" });
    const other = makeActor({ id: "a2", kind: "agent", label: "other" });
    const claim = makeClaim({ id: "c1", task_id: "t1", actor_id: "a1", phase: "execute" });
    // Listed first on purpose: only the task_id filter keeps it out of this task's headline.
    const elsewhere = makeClaim({ id: "c2", task_id: "t2", actor_id: "a2", phase: "plan" });
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        claimListHandler([elsewhere, claim]),
        agentListHandler([builder, other]),
        ...baseHandlers,
      ],
    });

    const region = await screen.findByRole("region", { name: "Eligibility" });
    await waitFor(() =>
      expect(region).toHaveTextContent("Claimed by builder (agent) for execution until"),
    );
    expect(region).not.toHaveTextContent("other (agent)");
    expect(region).not.toHaveTextContent("Execution can be claimed now.");
  });

  it("puts the eligibility region and the actions in the Next step section", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    const heading = await screen.findByRole("heading", { name: "Next step" });
    const section = heading.closest("section")!;
    expect(within(section).getByRole("region", { name: "Eligibility" })).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: "Claim execution" })).toBeInTheDocument();
  });

  function claimHandler(onClaim: (claim: Claim) => void = () => {}) {
    return http.post("/api/v1/projects/p1/tasks/t1/claims", () => {
      const claim = makeClaim({ id: "c1", task_id: "t1", phase: "execute" });
      onClaim(claim);
      return HttpResponse.json(
        { claim, lease_token: "lease-token-1", context: {} },
        { status: 201 },
      );
    });
  }

  it("shows the lease line instead of eligibility when this browser holds the claim", async () => {
    const user = userEvent.setup();
    const claims: Claim[] = [];
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        claimHandler((claim) => claims.push(claim)),
        claimListHandler(claims),
        ...baseHandlers,
      ],
    });

    await user.click(await screen.findByRole("button", { name: "Claim execution" }));

    expect(await screen.findByText(/You hold the execution claim until/)).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.queryByRole("region", { name: "Eligibility" })).not.toBeInTheDocument(),
    );
  });

  it("keeps eligibility beside a held lease that is no longer the task's active claim", async () => {
    const user = userEvent.setup();
    renderRoute("/projects/p1/tasks/t1", { handlers: [claimHandler(), ...baseHandlers] });

    await user.click(await screen.findByRole("button", { name: "Claim execution" }));

    expect(await screen.findByText(/You hold the execution claim until/)).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Eligibility" })).toBeInTheDocument();
  });

  it("shows edit link", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    const editLink = await screen.findByRole("link", { name: "Edit" });
    expect(editLink).toHaveAttribute("href", "/projects/p1/tasks/t1/edit");
  });

  it("shows breadcrumbs to project", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    const breadcrumb = await screen.findByRole("navigation", { name: "Breadcrumb" });
    expect(within(breadcrumb).getByRole("link", { name: "Space Game" })).toHaveAttribute(
      "href",
      "/projects/p1",
    );
    expect(within(breadcrumb).getByRole("link", { name: "Projects" })).toHaveAttribute("href", "/");
  });

  it("renders task action buttons from allowed_actions", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    expect(await screen.findByRole("button", { name: "Claim execution" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Accept" })).not.toBeInTheDocument();
  });

  it("shows error when task fails to load", async () => {
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [
        sessionHandler(),
        projectHandler(project),
        http.get("/api/v1/projects/:projectId/tasks/t1", () =>
          problemResponse(500, "internal-error", { title: "Task Error" }),
        ),
      ],
    });

    expect(await screen.findByText("Task Error")).toBeInTheDocument();
  });

  it("shows no actions when allowed_actions is empty", async () => {
    const taskNoActions = makeTask({
      ...task,
      eligibility: {
        ...task.eligibility,
        allowed_actions: [],
      },
    });

    renderRoute("/projects/p1/tasks/t1", {
      handlers: [...baseHandlers],
    });
    server.use(
      http.get("/api/v1/projects/:projectId/tasks/t1", () => HttpResponse.json(taskNoActions)),
    );

    await waitFor(() => expect(screen.getByText("No actions available")).toBeInTheDocument());
  });

  it("shows block reason when task has blocks", async () => {
    const blockedTask = makeTask({
      ...task,
      blocks: [
        { actor_id: "a1", reason: "Waiting on auth service", created_at: "2026-10-30T12:00:00Z" },
      ],
    });

    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });
    server.use(
      http.get("/api/v1/projects/:projectId/tasks/t1", () => HttpResponse.json(blockedTask)),
    );

    await waitFor(() =>
      expect(screen.getByText("Reason: Waiting on auth service")).toBeInTheDocument(),
    );
  });

  it("shows waiver reason when task has waivers", async () => {
    const waivedTask = makeTask({
      ...task,
      status: "cancelled",
      waivers: [
        { actor_id: "a1", reason: "Covered by platform team", created_at: "2026-10-30T12:00:00Z" },
      ],
    });

    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });
    server.use(
      http.get("/api/v1/projects/:projectId/tasks/t1", () => HttpResponse.json(waivedTask)),
    );

    await waitFor(() =>
      expect(screen.getByText("Reason: Covered by platform team")).toBeInTheDocument(),
    );
  });

  it("shows task type label from loaded types", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    const metadata = await screen.findByRole("region", { name: "Task metadata" });
    // The registry label replaces the raw type key once task types load.
    await waitFor(() => expect(metadata).toHaveTextContent("Code"));
    expect(metadata).not.toHaveTextContent("code_change");
  });

  it("shows capitalized review policy labels", async () => {
    renderRoute("/projects/p1/tasks/t1", { handlers: baseHandlers });

    const metadata = await screen.findByRole("region", { name: "Task metadata" });
    expect(metadata).toHaveTextContent("Agent");
    expect(metadata).toHaveTextContent("Human");
  });

  it("lists the task's documents and links to a new one", async () => {
    const finding = makeDocument({
      id: "d1",
      owner_kind: "task",
      owner_id: "t1",
      kind: "finding",
      title: "Targeting notes",
    });
    renderRoute("/projects/p1/tasks/t1", {
      handlers: [documentListHandler([finding]), ...baseHandlers],
    });

    const section = await screen.findByRole("region", { name: "Documents" });
    expect(await within(section).findByRole("link", { name: /Targeting notes/ })).toHaveAttribute(
      "href",
      "/projects/p1/documents/d1",
    );
    expect(within(section).getByText("Finding")).toBeInTheDocument();
    expect(within(section).getByRole("link", { name: "New document" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/new?owner_kind=task&owner_id=t1",
    );
  });
});
