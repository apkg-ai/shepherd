import { api, get, post } from "./api";

/** A project with one goal, one epic and one task with the given settings. */
export async function seedTask(name: string, task: object = {}, settings: object = {}) {
  const project = await post("/api/v1/projects", {
    name,
    // Memory off: these seeded hierarchies are not about the memory task.
    settings: {
      proposal_gate: true,
      planning_required: false,
      plan_review: "human",
      work_review: "human",
      memory: false,
      ...settings,
    },
  });
  const goal = await post(`/api/v1/projects/${project.id}/goals`, { title: `${name} goal` });
  const epic = await post(`/api/v1/projects/${project.id}/epics`, {
    goal_id: goal.id,
    title: `${name} epic`,
  });
  const created = await post(`/api/v1/projects/${project.id}/tasks`, {
    epic_id: epic.id,
    title: `${name} task`,
    type_key: "code",
    ...task,
  });
  return { projectId: project.id as string, epicId: epic.id as string, task: created };
}

/** Writes the project's memory document and a second revision, so the panel shows a diff. */
export async function seedMemory(projectId: string) {
  const memory = await post(`/api/v1/projects/${projectId}/documents`, {
    owner_kind: "project",
    owner_id: projectId,
    kind: "memory",
    title: "Project memory",
    body: "## Decisions\n\n- Card numbers never leave the vault service.\n",
    links: [],
  });
  await api(
    "POST",
    `/api/v1/projects/${projectId}/documents/${memory.id}/revisions`,
    {
      body: "## Decisions\n\n- Card numbers never leave the vault service.\n\n## Conventions\n\n- Every money movement is idempotent.\n",
      links: [],
    },
    { ifMatch: memory.revision },
  );
  return memory;
}

export async function createAgent(label: string) {
  const created = await post("/api/v1/agents", { label });
  return { id: created.actor.id as string, token: created.token as string };
}

/**
 * The agent claims execution, writes a finding and reports success, leaving a
 * pending work submission under the task's work-review policy.
 */
export async function agentSubmitsWork(projectId: string, taskId: string, token: string) {
  const task = await get(`/api/v1/projects/${projectId}/tasks/${taskId}`);
  const grant = await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${taskId}/claims`,
    { phase: "execute" },
    { token, ifMatch: task.revision },
  );
  const finding = await api(
    "POST",
    `/api/v1/projects/${projectId}/documents`,
    {
      owner_kind: "task",
      owner_id: taskId,
      kind: "finding",
      title: "Agent finding",
      body: "Parser handles every case.",
      links: [],
    },
    { token },
  );
  await api(
    "POST",
    `/api/v1/projects/${projectId}/claims/${grant.claim.id}/report`,
    {
      outcome: "succeeded",
      summary: "Implemented the parser.",
      document_revision_ids: [finding.latest_revision_id],
      links: [],
    },
    { token, headers: { "X-Lease-Token": grant.lease_token } },
  );
  return pendingSubmission(projectId, taskId);
}

export async function pendingSubmission(projectId: string, taskId: string) {
  const page = await get(
    `/api/v1/projects/${projectId}/submissions?task_id=${taskId}&status=pending`,
  );
  return page.items[0];
}
