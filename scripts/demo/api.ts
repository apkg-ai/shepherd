/** REST helper for the demo seed: one call shape, then the workflow helpers on top. */

function env(name: string): string {
  const value = process.env[name];
  if (value === undefined) throw new Error(`${name} must be set; run the seed through scripts/demo.sh`);
  return value;
}

const BASE = env("BASE");
const OWNER_TOKEN = env("OWNER_TOKEN");

export type Json = Record<string, any>;

export interface CallOptions {
  /** Bearer token to act as; defaults to the owner. */
  token?: string;
  ifMatch?: number;
  lease?: string;
}

/** Authenticated REST call; throws on any non-2xx. A 204 answer returns null. */
export async function api(
  method: string,
  path: string,
  body?: object,
  o: CallOptions = {},
): Promise<Json | null> {
  const res = await fetch(`${BASE}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${o.token ?? OWNER_TOKEN}`,
      "Content-Type": "application/json",
      "Idempotency-Key": crypto.randomUUID(),
      ...(o.ifMatch !== undefined && { "If-Match": `"${o.ifMatch}"` }),
      ...(o.lease !== undefined && { "X-Lease-Token": o.lease }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${await res.text()}`);
  return res.status === 204 ? null : ((await res.json()) as Json);
}

export const projectPath = (p: string) => `/api/v1/projects/${p}`;

/** The task's current revision, read right before each conditional command. */
export async function rev(p: string, t: string): Promise<number> {
  const task = await api("GET", `${projectPath(p)}/tasks/${t}`);
  return task!.revision as number;
}

/** Appends a revision to a document, guarded by the document's own revision. */
export async function revise(
  p: string,
  token: string | undefined,
  documentId: string,
  body: string,
): Promise<Json> {
  const document = (await api("GET", `${projectPath(p)}/documents/${documentId}`))!;
  return (await api(
    "POST",
    `${projectPath(p)}/documents/${documentId}/revisions`,
    { body, links: [] },
    { token, ifMatch: document.revision as number },
  ))!;
}

export async function agent(label: string): Promise<string> {
  const created = await api("POST", "/api/v1/agents", { label });
  return created!.token as string;
}

export async function task(
  p: string,
  epic: string,
  title: string,
  description: string,
  extra: object = {},
  token?: string,
): Promise<Json> {
  return (await api(
    "POST",
    `${projectPath(p)}/tasks`,
    { epic_id: epic, title, description, type_key: "code", ...extra },
    { token },
  ))!;
}

export async function doc(
  p: string,
  token: string | undefined,
  ownerKind: string,
  ownerId: string,
  kind: string,
  title: string,
  body: string,
): Promise<Json> {
  return (await api(
    "POST",
    `${projectPath(p)}/documents`,
    { owner_kind: ownerKind, owner_id: ownerId, kind, title, body, links: [] },
    { token },
  ))!;
}

/** Claims the plan phase, writes the plan document, selects it and reports. */
export async function plan(p: string, t: string, token: string, title: string, body: string): Promise<void> {
  const grant = (await api(
    "POST",
    `${projectPath(p)}/tasks/${t}/claims`,
    { phase: "plan" },
    { token, ifMatch: await rev(p, t) },
  ))!;
  const d = await doc(p, token, "task", t, "plan", title, body);
  await api(
    "POST",
    `${projectPath(p)}/tasks/${t}/plan`,
    { document_revision_id: d.latest_revision_id },
    { token, ifMatch: await rev(p, t) },
  );
  await api(
    "POST",
    `${projectPath(p)}/claims/${grant.claim.id}/report`,
    {
      outcome: "succeeded",
      summary: `Planned: ${title}.`,
      document_revision_ids: [d.latest_revision_id],
      links: [],
      client: "claude-code",
      client_session_id: crypto.randomUUID(),
    },
    { token, lease: grant.lease_token },
  );
}

/** Claims the execute phase, writes a handoff document and reports. */
export async function execute(
  p: string,
  t: string,
  token: string,
  summary: string,
  finding: string,
  extra: object = {},
): Promise<void> {
  const grant = (await api(
    "POST",
    `${projectPath(p)}/tasks/${t}/claims`,
    { phase: "execute" },
    { token, ifMatch: await rev(p, t) },
  ))!;
  const d = await doc(p, token, "task", t, "handoff", "Handoff", finding);
  await api(
    "POST",
    `${projectPath(p)}/claims/${grant.claim.id}/report`,
    { outcome: "succeeded", summary, document_revision_ids: [d.latest_revision_id], links: [], ...extra },
    { token, lease: grant.lease_token },
  );
}

async function pending(p: string, t: string): Promise<Json> {
  const page = (await api("GET", `${projectPath(p)}/submissions?task_id=${t}&status=pending`))!;
  const submission = page.items[0] as Json | undefined;
  if (submission === undefined) throw new Error(`no pending submission on task ${t}`);
  return submission;
}

export async function ownerReview(p: string, t: string, decision: string, reason: string): Promise<void> {
  const s = await pending(p, t);
  await api("POST", `${projectPath(p)}/submissions/${s.id}/reviews`, { decision, reason }, { ifMatch: s.revision });
}

/** An agent claims the pending submission's review phase and posts the review. */
export async function agentReview(
  p: string,
  t: string,
  token: string,
  decision: string,
  reason: string,
): Promise<void> {
  const s = await pending(p, t);
  const grant = (await api(
    "POST",
    `${projectPath(p)}/tasks/${t}/claims`,
    { phase: "review", submission_id: s.id },
    { token, ifMatch: await rev(p, t) },
  ))!;
  await api(
    "POST",
    `${projectPath(p)}/submissions/${s.id}/reviews`,
    { decision, reason, claim_id: grant.claim.id },
    { token, ifMatch: s.revision, lease: grant.lease_token },
  );
}
