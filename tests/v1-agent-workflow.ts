/**
 * Proves docs/agent-guide.md against a live daemon: every command, tool and error it cites
 * exists, and its loop works with separate planner, reviewer and executor credentials.
 * The commands and tools docs/03-api.md cites must exist too.
 */
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { guideErrorsAsserted, guideNamesExist } from "./lib/guide-claims.ts";
import { type Json, McpSession } from "./lib/mcp-stdio.ts";

const { values } = parseArgs({
  options: {
    url: { type: "string" },
    "owner-token-file": { type: "string" },
    "planner-token-file": { type: "string" },
    "reviewer-token-file": { type: "string" },
    "executor-token-file": { type: "string" },
    cli: { type: "string" },
    mcp: { type: "string" },
  },
});

function arg(name: keyof typeof values): string {
  const value = values[name];
  if (!value) {
    throw new Error(`--${name} is required`);
  }
  return value;
}

const url = arg("url");
const cliBin = arg("cli");
const mcpBin = arg("mcp");
const tokens = {
  owner: arg("owner-token-file"),
  planner: arg("planner-token-file"),
  reviewer: arg("reviewer-token-file"),
  executor: arg("executor-token-file"),
};
const scratch = mkdtempSync(join(tmpdir(), "shepherd-handoff."));

const key = () => randomUUID();

function run(bin: string, argv: string[]) {
  return spawnSync(bin, argv, { encoding: "utf8", input: "", timeout: 30_000 });
}

/** `shepherd --json LINE` as one actor, LINE written as the guide writes it. */
function shepherd(token: string, line: string): Json {
  const result = run(cliBin, ["--url", url, "--token-file", token, "--json", ...line.split(/\s+/)]);
  assert.equal(result.status, 0, `shepherd ${line}: ${result.stderr}`);
  return JSON.parse(result.stdout);
}

/** `shepherd --json LINE` that must fail with `exit`; returns the Problem from stderr. */
function shepherdRefused(token: string, line: string, exit: number): Json {
  const result = run(cliBin, ["--url", url, "--token-file", token, "--json", ...line.split(/\s+/)]);
  assert.equal(result.status, exit, `shepherd ${line}: ${result.stdout}${result.stderr}`);
  return JSON.parse(result.stderr);
}

/** Writes a request body to a new scratch file, as the guide's --body-file examples do. */
function body(value: Json): string {
  const path = join(scratch, `${randomUUID()}.json`);
  writeFileSync(path, JSON.stringify(value), { mode: 0o600 });
  return path;
}

const listed = (page: Json, id: string) => page.items.some((item: Json) => item.id === id);

interface Game {
  P: string;
  targeting: string;
  fixtures: string;
  T: string;
}

const epicStatus = ({ P, targeting }: Game) =>
  shepherd(tokens.owner, `api getEpic --project-id ${P} --epic-id ${targeting}`).status;

/** Owner setup: Targeting depends on Combat foundation; its task needs an agent-reviewed plan. */
function spaceGame(): Game {
  const owner = (line: string) => shepherd(tokens.owner, line);
  // Memory off: a memory task would keep Combat foundation, and so Targeting, waiting.
  const settings = {
    proposal_gate: true,
    planning_required: false,
    plan_review: "human",
    work_review: "human",
    memory: false,
  };
  const P = owner(
    `api createProject --body-file ${body({ name: "Space Game guide", settings })} --idempotency-key ${key()}`,
  ).id;
  const create = (op: string, value: Json) =>
    owner(`api ${op} --project-id ${P} --body-file ${body(value)} --idempotency-key ${key()}`).id;
  const goal = create("createGoal", { title: "Combat prototype" });
  const foundation = create("createEpic", { goal_id: goal, title: "Combat foundation" });
  const targeting = create("createEpic", { goal_id: goal, title: "Targeting" });
  create("createDependency", {
    level: "epic",
    dependent_id: targeting,
    prerequisite_id: foundation,
  });
  const fixtures = create("createTask", {
    epic_id: foundation,
    title: "Define combat fixtures",
    type_key: "research",
    work_review: "none",
  });
  const T = create("createTask", {
    epic_id: targeting,
    title: "Implement targeting",
    type_key: "code",
    planning_required: true,
    plan_review: "agent",
    work_review: "human",
  });
  return { P, targeting, fixtures, T };
}

/** The guide's CLI planning session, command for command. Returns the plan revision V. */
function planWithCli(game: Game): string {
  const { P, T } = game;
  const as = (line: string) => shepherd(tokens.planner, line);
  assert.ok(
    listed(as(`work list --project-id ${P} --phase plan`), T),
    "plan work lists the task early",
  );
  const R = as(`task get --project-id ${P} --task-id ${T}`).revision;
  const claimLine = `task claim --project-id ${P} --task-id ${T} --phase plan --if-match ${R} --idempotency-key ${key()} --save-lease`;
  const claimed = as(`${claimLine} ${join(scratch, "lost.lease")}`).claim;
  assert.equal(epicStatus(game), "open", "planning does not make the epic active");
  // cli_lease_recovered_by_replay: the same claim and key into a new lease file.
  const lease = join(scratch, "t.lease");
  assert.equal(
    as(`${claimLine} ${lease}`).claim.id,
    claimed.id,
    "the replay returns the same claim",
  );
  as(`task context --project-id ${P} --task-id ${T}`);
  as(`claim renew --lease-file ${lease} --idempotency-key ${key()}`);
  const plan = body({
    owner_kind: "task",
    owner_id: T,
    kind: "plan",
    title: "Plan",
    body: "Nearest valid target; deterministic ties; test no candidates.",
    links: [],
  });
  const V = as(
    `api createDocument --project-id ${P} --body-file ${plan} --idempotency-key ${key()}`,
  ).latest_revision_id;
  const planning = as(`task get --project-id ${P} --task-id ${T}`);
  assert.deepEqual([planning.status, planning.phase], ["active", "planning"]);
  const R2 = planning.revision;
  const select = body({ document_revision_id: V });
  as(
    `api selectTaskPlan --project-id ${P} --task-id ${T} --body-file ${select} --if-match ${R2} --idempotency-key ${key()}`,
  );
  const report = body({
    outcome: "succeeded",
    summary: "Plan drafted.",
    document_revision_ids: [V],
    links: [],
  });
  const reportLine = `claim report --lease-file ${lease} --body-file ${report} --idempotency-key ${key()}`;
  const session = as(reportLine);
  assert.equal(as(reportLine).id, session.id, "a same-key retry returns the original session");
  assert.equal(as(`task get --project-id ${P} --task-id ${T}`).phase, "plan_review");
  return V;
}

/** The guide's "Reviewing" paragraph, with the reviewer's own credential. */
function reviewWithCli({ P, T }: Game, plannerId: string): void {
  const as = (line: string) => shepherd(tokens.reviewer, line);
  assert.ok(
    listed(as(`work list --project-id ${P} --phase review`), T),
    "review work lists the task",
  );
  const pending = as(`api listSubmissions --project-id ${P} --task-id ${T} --status pending`).items;
  assert.equal(pending.length, 1);
  const S = pending[0];
  assert.deepEqual([S.kind, S.policy, S.producer_id], ["plan", "agent", plannerId]);
  const R = as(`task get --project-id ${P} --task-id ${T}`).revision;
  const lease = join(scratch, "r.lease");
  const reviewClaim = `task claim --project-id ${P} --task-id ${T} --phase review --submission-id ${S.id} --if-match ${R} --save-lease ${lease} --idempotency-key`;
  const own = shepherdRefused(tokens.planner, `${reviewClaim} ${key()}`, 3);
  assert.equal(own.code, "producer_cannot_review");
  const grant = as(`${reviewClaim} ${key()}`);
  for (const revision of S.document_revision_ids) {
    as(`api getDocumentRevision --project-id ${P} --revision-id ${revision}`);
  }
  const review = body({
    decision: "approve",
    reason: "Cases cover empty and tied candidates.",
    claim_id: grant.claim.id,
  });
  const decided = as(
    `submission review --project-id ${P} --submission-id ${S.id} --body-file ${review} --if-match ${S.revision} --idempotency-key ${key()} --lease-file ${lease}`,
  );
  assert.equal(decided.decision, "approve");
  const task = as(`task get --project-id ${P} --task-id ${T}`);
  assert.deepEqual([task.phase, task.accepted_plan_submission_ids], ["execution", [S.id]]);
}

/** One execute session through the MCP tools in the guide's table; returns the claim's context. */
async function executeWithMcp(mcp: McpSession, P: string, T: string, kind: string): Promise<Json> {
  const revision = (await mcp.ok("shepherd_get_task", { project_id: P, task_id: T })).revision;
  const grant = await mcp.ok("shepherd_claim_task", {
    project_id: P,
    task_id: T,
    phase: "execute",
    expected_revision: revision,
    idempotency_key: key(),
  });
  const claim_id = grant.claim.id;
  await mcp.ok("shepherd_get_task_context", { project_id: P, task_id: T });
  await mcp.ok("shepherd_renew_claim", { project_id: P, claim_id, idempotency_key: key() });
  const output = await mcp.ok("shepherd_create_document", {
    project_id: P,
    owner_kind: "task",
    owner_id: T,
    kind,
    title: "Handoff",
    body: "Objective, plan followed, work done, validation and results, next action.",
    links: [],
    idempotency_key: key(),
  });
  await mcp.ok("shepherd_report_claim", {
    project_id: P,
    claim_id,
    outcome: "succeeded",
    summary: "Work recorded.",
    document_revision_ids: [output.latest_revision_id],
    links: [],
    idempotency_key: key(),
  });
  return grant.context;
}

/** After an adapter restart, the same claim call and key re-attach the lease. */
async function mcpRestartReattachesLease(P: string, T: string): Promise<void> {
  const first = await McpSession.start(mcpBin, url, tokens.executor);
  const revision = (await first.ok("shepherd_get_task", { project_id: P, task_id: T })).revision;
  const claim = {
    project_id: P,
    task_id: T,
    phase: "execute",
    expected_revision: revision,
    idempotency_key: key(),
  };
  const grant = await first.ok("shepherd_claim_task", claim);
  assert.equal(await first.close(), 0);
  const claim_id = grant.claim.id;
  const second = await McpSession.start(mcpBin, url, tokens.executor);
  try {
    assert.equal((await second.ok("shepherd_claim_task", claim)).claim.id, claim_id);
    await second.ok("shepherd_release_claim", { project_id: P, claim_id, idempotency_key: key() });
  } finally {
    assert.equal(await second.close(), 0);
  }
  const third = await McpSession.start(mcpBin, url, tokens.executor);
  try {
    assert.equal((await third.ok("shepherd_claim_task", claim)).claim.id, claim_id);
    const renew = { project_id: P, claim_id, idempotency_key: key() };
    assert.equal((await third.refused("shepherd_renew_claim", renew)).code, "lease_invalid");
  } finally {
    assert.equal(await third.close(), 0);
  }
}

/** The owner adds a note and a revision of it after the plan was approved. */
function newerUnselectedNote({ P, T }: Game): void {
  const owner = (line: string) => shepherd(tokens.owner, line);
  const note = body({
    owner_kind: "task",
    owner_id: T,
    kind: "note",
    title: "Later idea",
    body: "Maybe prefer the weakest target.",
    links: [],
  });
  const doc = owner(
    `api createDocument --project-id ${P} --body-file ${note} --idempotency-key ${key()}`,
  );
  const revision = body({ body: "Prefer the weakest target.", links: [] });
  owner(
    `document append --project-id ${P} --document-id ${doc.id} --body-file ${revision} --if-match ${doc.revision} --idempotency-key ${key()}`,
  );
}

async function main(): Promise<void> {
  // Command lines are split on whitespace like a shell would, so no path may contain any.
  assert.ok(!/\s/.test(scratch), `scratch directory ${scratch} contains whitespace`);
  const ids = Object.values(tokens).map((token) => shepherd(token, "api getPrincipal").id);
  assert.equal(
    new Set(ids).size,
    4,
    "owner, planner, reviewer and executor are distinct identities",
  );

  const guide = readFileSync(new URL("../docs/agent-guide.md", import.meta.url), "utf8");
  const api = readFileSync(new URL("../docs/03-api.md", import.meta.url), "utf8");
  const planner = await McpSession.start(mcpBin, url, tokens.planner);
  try {
    const tools = new Set(await planner.toolNames());
    for (const doc of [guide, api]) {
      guideNamesExist(doc, tools, (path) => run(cliBin, [...path, "--help"]));
    }
  } finally {
    assert.equal(await planner.close(), 0);
  }
  console.log("ok guide_names_exist");
  guideErrorsAsserted(
    guide,
    readFileSync(new URL("./hurl/10-v1-agent-handoff.hurl", import.meta.url), "utf8"),
  );
  console.log("ok guide_errors_asserted");

  const refused = run(mcpBin, ["--url", url, "--token-file", tokens.owner]);
  assert.equal(refused.status, 3, `shepherd-mcp with the owner token: ${refused.stderr}`);
  assert.equal(refused.stdout, "");
  console.log("ok mcp_refuses_owner_token");

  const game = spaceGame();
  const V = planWithCli(game);
  console.log("ok cli_lease_recovered_by_replay");
  const [, plannerId] = ids;
  reviewWithCli(game, plannerId);
  const executor = await McpSession.start(mcpBin, url, tokens.executor);
  try {
    const work = () => executor.ok("shepherd_list_work", { project_id: game.P, phase: "execute" });
    assert.ok(!listed(await work(), game.T), "execution waits for the predecessor epic");
    await executeWithMcp(executor, game.P, game.fixtures, "finding");
    await mcpRestartReattachesLease(game.P, game.T);
    console.log("ok mcp_restart_reattaches_lease");
    assert.ok(listed(await work(), game.T), "execution opens once the predecessor is done");
    newerUnselectedNote(game);
    const context = await executeWithMcp(executor, game.P, game.T, "handoff");
    assert.equal(context.selected_plan[0].id, V, "a newer unselected note does not replace V");
    assert.equal(epicStatus(game), "active", "execution makes the epic active");
  } finally {
    assert.equal(await executor.close(), 0);
  }

  const owner = (line: string) => shepherd(tokens.owner, line);
  const [W] = owner(
    `api listSubmissions --project-id ${game.P} --task-id ${game.T} --status pending`,
  ).items;
  const approve = body({ decision: "approve", reason: "Handoff verified." });
  owner(
    `submission review --project-id ${game.P} --submission-id ${W.id} --body-file ${approve} --if-match ${W.revision} --idempotency-key ${key()}`,
  );
  const done = owner(`task get --project-id ${game.P} --task-id ${game.T}`);
  assert.deepEqual([done.status, done.phase], ["done", "complete"]);
  console.log("ok guide_loop_planner_reviewer_executor");
}

try {
  await main();
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
