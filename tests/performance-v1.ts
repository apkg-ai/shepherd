/**
 * plan/13 performance acceptance (A22). `load` seeds the envelope into a running daemon and
 * measures work discovery and paginated reads under ten working agents; `check` reads the
 * stopped daemon's database for the workflow invariants; `report` joins a run's results.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";

import { Api, type Json, type Reply, stats } from "./lib/perf-http.ts";
import { report } from "./lib/perf-report.ts";
import { seed } from "./lib/perf-seed.ts";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    url: { type: "string" },
    "owner-token-file": { type: "string" },
    db: { type: "string" },
    out: { type: "string" },
    dir: { type: "string" },
    "exit-codes": { type: "string" },
  },
});

function arg(name: keyof typeof values): string {
  const value = values[name];
  if (!value) throw new Error(`--${name} is required`);
  return value;
}

const PROJECTS = 20;
const AGENTS = 10;
const WARMUP = 100;
const MEASURED = 1_000;
const BUDGET_MS = Number(process.env["SHEPHERD_PERF_BUDGET_MS"] ?? 300);

type Op = "listWork" | "listTasks" | "listHistory";
const OPS: Op[] = ["listWork", "listTasks", "listHistory"];

const samples: Record<Op, number[]> = { listWork: [], listTasks: [], listHistory: [] };
const activity = { rounds: 0, claims: 0, races: 0, reports: 0, reviews: 0 };
const unexpected: string[] = [];

const enough = () => OPS.every((op) => samples[op].length >= WARMUP + MEASURED);

function expect(reply: Reply, what: string, allowed: number[]): boolean {
  if (allowed.includes(reply.status)) return reply.status < 300;
  unexpected.push(`${what}: ${reply.status} ${JSON.stringify(reply.body).slice(0, 300)}`);
  return false;
}

function measured(op: Op, reply: Reply) {
  samples[op].push(reply.ms);
  expect(reply, op, [200]);
}

/** A lost claim race is expected under contention; anything else is not. */
function claimed(reply: Reply, what: string): boolean {
  if (reply.status === 409 || reply.status === 412) {
    activity.races++;
    return false;
  }
  const won = expect(reply, what, [201]);
  if (won) activity.claims++;
  return won;
}

async function reviewOne(api: Api, p: string) {
  const work = await api.call("GET", `${p}/work?phase=review`);
  measured("listWork", work);
  const task: Json | undefined = work.body.items?.[0];
  if (!task) return;
  const reason = task["eligibility"].reasons.find(
    (r: Json) => r["code"] === "work_review_required",
  );
  if (!reason) return;
  const grant = await api.call("POST", `${p}/tasks/${task["id"]}/claims`, {
    body: { phase: "review", submission_id: reason["resource_id"] },
    ifMatch: task["revision"],
  });
  if (!claimed(grant, "claim review")) return;
  const submission = await api.ok("GET", `${p}/submissions/${reason["resource_id"]}`);
  const review = await api.call("POST", `${p}/submissions/${submission["id"]}/reviews`, {
    body: { decision: "approve", reason: "checked", claim_id: grant.body["claim"].id },
    ifMatch: submission["revision"],
    lease: grant.body["lease_token"],
  });
  if (expect(review, "review", [201])) activity.reviews++;
}

async function executeOne(api: Api, p: string, pick: number) {
  const work = await api.call("GET", `${p}/work?phase=execute`);
  measured("listWork", work);
  const items: Json[] = work.body.items ?? [];
  const task = items[pick % Math.max(1, Math.min(items.length, 8))];
  if (!task) return;
  const grant = await api.call("POST", `${p}/tasks/${task["id"]}/claims`, {
    body: { phase: "execute" },
    ifMatch: task["revision"],
  });
  if (!claimed(grant, "claim execute")) return;
  expect(await api.call("GET", `${p}/tasks/${task["id"]}/context`), "context", [200]);
  const finding = await api.ok("POST", `${p}/documents`, {
    body: {
      owner_kind: "task",
      owner_id: task["id"],
      kind: "finding",
      title: "Findings",
      body: "Measured under load.",
      links: [],
    },
  });
  const report = await api.call("POST", `${p}/claims/${grant.body["claim"].id}/report`, {
    body: {
      outcome: "succeeded",
      summary: "done",
      document_revision_ids: [finding["latest_revision_id"]],
      links: [],
    },
    lease: grant.body["lease_token"],
  });
  if (expect(report, "report", [201])) activity.reports++;
}

/** Walks one more page of `list`, starting over after the last. */
async function nextPage(
  api: Api,
  p: string,
  list: "tasks" | "history",
  cursors: Map<string, string>,
) {
  const key = `${p}/${list}`;
  const cursor = cursors.get(key);
  const query = cursor ? `?cursor=${encodeURIComponent(cursor)}` : "";
  const page = await api.call("GET", `${p}/${list}${query}`);
  measured(list === "tasks" ? "listTasks" : "listHistory", page);
  const next = page.body["next_cursor"];
  if (next) cursors.set(key, next);
  else cursors.delete(key);
}

async function agent(api: Api, index: number, projects: string[]) {
  const cursors = new Map<string, string>();
  for (let round = 0; !enough(); round++) {
    const p = `/api/v1/projects/${projects[(index * 7 + round) % projects.length]}`;
    await reviewOne(api, p);
    await executeOne(api, p, index + round);
    await nextPage(api, p, "tasks", cursors);
    await nextPage(api, p, "history", cursors);
    activity.rounds++;
  }
}

async function load() {
  const base = arg("url");
  const owner = new Api(base, readFileSync(arg("owner-token-file"), "utf8").trim());
  const seeded = await seed(owner, PROJECTS);
  const agents = [];
  for (let i = 0; i < AGENTS; i++) {
    const issued = await owner.ok("POST", "/api/v1/agents", { body: { label: `perf ${i}` } });
    agents.push(new Api(base, issued["token"]));
  }
  const started = performance.now();
  await Promise.all(agents.map((api, i) => agent(api, i, seeded.projects)));
  const loadMs = Math.round(performance.now() - started);

  const operations = Object.fromEntries(OPS.map((op) => [op, stats(samples[op].slice(WARMUP))]));
  const failures = [
    ...OPS.filter((op) => operations[op]!.p95 > BUDGET_MS).map(
      (op) => `${op} p95 ${operations[op]!.p95} ms exceeds ${BUDGET_MS} ms`,
    ),
    ...OPS.filter((op) => operations[op]!.count < MEASURED).map(
      (op) => `${op} measured ${operations[op]!.count} < ${MEASURED}`,
    ),
    ...(unexpected.length ? [`${unexpected.length} unexpected replies`] : []),
    ...(activity.reports === 0 || activity.reviews === 0 ? ["the agents completed no work"] : []),
  ];
  const result = {
    budget_ms: BUDGET_MS,
    warmup: WARMUP,
    envelope: { projects: PROJECTS, tasks_per_project: seeded.tasksPerProject, agents: AGENTS },
    seeding_ms: seeded.timings,
    load_ms: loadMs,
    operations,
    activity,
    unexpected: unexpected.slice(0, 20),
    failures,
  };
  writeFileSync(arg("out"), `${JSON.stringify(result, null, 2)}\n`);
  console.log("operation | measured | p50 ms | p95 ms | p99 ms | max ms");
  for (const op of OPS) {
    const s = operations[op]!;
    console.log(`${op} | ${s.count} | ${s.p50} | ${s.p95} | ${s.p99} | ${s.max}`);
  }
  console.log(JSON.stringify({ activity, seeding_ms: seeded.timings, load_ms: loadMs }));
  for (const failure of failures) console.error(`performance: FAIL ${failure}`);
  for (const line of unexpected.slice(0, 5)) console.error(`performance: ${line}`);
  if (failures.length) process.exitCode = 1;
}

/** Each query lists what breaks one workflow invariant. */
const INVARIANTS: [string, string][] = [
  [
    "more than one active claim on a task",
    "SELECT task_id FROM claims WHERE status = 'active' GROUP BY task_id HAVING COUNT(*) > 1",
  ],
  [
    "active claim on terminal work",
    `SELECT c.id FROM claims c JOIN tasks t ON t.id = c.task_id
     WHERE c.status = 'active' AND t.status IN ('done', 'cancelled')`,
  ],
  [
    "attempt count differs from execute reports",
    `SELECT t.id FROM tasks t WHERE t.attempt_count !=
     (SELECT COUNT(*) FROM sessions s WHERE s.task_id = t.id AND s.phase = 'execute')`,
  ],
  [
    "more than one pending submission on a task",
    "SELECT task_id FROM submissions WHERE status = 'pending' GROUP BY task_id HAVING COUNT(*) > 1",
  ],
  [
    "pending submission on terminal work",
    `SELECT s.id FROM submissions s JOIN tasks t ON t.id = s.task_id
     WHERE s.status = 'pending' AND t.status IN ('done', 'cancelled')`,
  ],
  [
    "agent review by the producer",
    `SELECT r.id FROM reviews r JOIN submissions s ON s.id = r.submission_id
     WHERE r.actor_id = s.producer_id AND s.policy = 'agent'`,
  ],
  [
    "done task with an unfinished prerequisite",
    `SELECT d.id FROM task_dependencies d JOIN tasks a ON a.id = d.dependent_id
     JOIN tasks b ON b.id = d.prerequisite_id WHERE a.status = 'done' AND b.status != 'done'`,
  ],
  [
    "done epic with unfinished required tasks",
    `SELECT e.id FROM epics e WHERE e.status = 'done' AND EXISTS (SELECT 1 FROM tasks t
     WHERE t.epic_id = e.id AND t.waiver_actor_id IS NULL AND t.status != 'done')`,
  ],
];

function check() {
  const db = new DatabaseSync(arg("db"), { readOnly: true });
  const violations = Object.fromEntries(
    INVARIANTS.map(([rule, sql]) => [rule, db.prepare(sql).all().length]),
  );
  const totals = db
    .prepare(
      `SELECT (SELECT COUNT(*) FROM projects) AS projects, (SELECT COUNT(*) FROM tasks) AS tasks,
       (SELECT COUNT(*) FROM tasks WHERE status = 'done') AS done,
       (SELECT COUNT(*) FROM sessions) AS sessions, (SELECT COUNT(*) FROM reviews) AS reviews`,
    )
    .get();
  db.close();
  const broken = Object.entries(violations).filter(([, count]) => count > 0);
  writeFileSync(arg("out"), `${JSON.stringify({ violations, totals }, null, 2)}\n`);
  console.log(JSON.stringify({ totals, violations: broken.length }));
  for (const [rule, count] of broken) console.error(`performance: FAIL ${rule}: ${count}`);
  if (broken.length) process.exitCode = 1;
}

switch (positionals[0]) {
  case "load":
    await load();
    break;
  case "check":
    check();
    break;
  case "report": {
    const root = new URL("..", import.meta.url).pathname;
    const codes = Object.fromEntries(
      arg("exit-codes")
        .split(",")
        .map((entry) => entry.split("="))
        .map(([step, code]) => [step!, Number(code)]),
    );
    if (!report(root, arg("dir"), codes)) process.exitCode = 1;
    break;
  }
  default:
    throw new Error("usage: performance-v1.ts load|check|report …");
}
