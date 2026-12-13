/**
 * Drives an extracted release archive against its running daemon: UI assets, browser login,
 * the CLI over the hierarchy and the MCP server with an agent token (plan/13 release smoke).
 */
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { type Json, McpSession } from "./lib/mcp-stdio.ts";

const { values } = parseArgs({
  options: {
    url: { type: "string" },
    "owner-token-file": { type: "string" },
    "bin-dir": { type: "string" },
    record: { type: "string" },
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
const ownerToken = arg("owner-token-file");
const bin = arg("bin-dir");
const scratch = mkdtempSync(join(tmpdir(), "shepherd-release."));

function shepherd(token: string, argv: string[]): Json {
  const result = spawnSync(
    join(bin, "shepherd"),
    ["--url", url, "--token-file", token, "--json", ...argv],
    { encoding: "utf8", input: "", timeout: 30_000 },
  );
  assert.equal(result.status, 0, `shepherd ${argv.join(" ")}: ${result.stderr}`);
  return JSON.parse(result.stdout);
}

function body(value: Json): string {
  const path = join(scratch, `${randomUUID()}.json`);
  writeFileSync(path, JSON.stringify(value), { mode: 0o600 });
  return path;
}

async function uiServesEveryAsset(): Promise<void> {
  const index = await fetch(`${url}/`);
  assert.equal(index.status, 200);
  const html = await index.text();
  assert.match(html, /<div id="root">/);
  const assets = [...html.matchAll(/(?:src|href)="(\/[^"]+)"/g)].map(([, path]) => path);
  assert.ok(assets.length > 0, "the index references its bundles");
  for (const path of assets) {
    const asset = await fetch(`${url}${path}`);
    assert.equal(asset.status, 200, path);
    await asset.arrayBuffer();
  }
}

async function ownerSignsIn(token: string): Promise<void> {
  const login = await fetch(`${url}/api/v1/session`, {
    method: "POST",
    headers: { Origin: url, "Content-Type": "application/json" },
    body: JSON.stringify({ owner_token: readFileSync(token, "utf8").trim() }),
  });
  assert.equal(login.status, 201, await login.clone().text());
  const cookie = login.headers.get("set-cookie")?.split(";")[0];
  assert.match(cookie ?? "", /^shepherd_session=/);
  const session = await fetch(`${url}/api/v1/session`, { headers: { Cookie: cookie ?? "" } });
  assert.equal(session.status, 200);
  assert.equal((await session.json()).actor.kind, "human");
}

/** Owner creates project → goal → epic → task through the CLI; returns their ids. */
function cliBuildsHierarchy(): { P: string; T: string } {
  const owner = (argv: string[]) => shepherd(ownerToken, argv);
  const P = owner([
    "api",
    "createProject",
    "--body-file",
    body({ name: "Release smoke" }),
    "--idempotency-key",
    randomUUID(),
  ]).id;
  const create = (op: string, value: Json) =>
    owner([
      "api",
      op,
      "--project-id",
      P,
      "--body-file",
      body(value),
      "--idempotency-key",
      randomUUID(),
    ]).id;
  const goal = create("createGoal", { title: "Ship" });
  const epic = create("createEpic", { goal_id: goal, title: "Package" });
  const T = create("createTask", { epic_id: epic, title: "Smoke test", type_key: "code" });
  const task = owner(["task", "get", "--project-id", P, "--task-id", T]);
  assert.deepEqual([task.title, task.epic_id], ["Smoke test", epic]);
  return { P, T };
}

async function mcpReadsTask(P: string, T: string): Promise<void> {
  const agentToken = join(scratch, "agent.token");
  shepherd(ownerToken, [
    "api",
    "createAgent",
    "--body-file",
    body({ label: "release-smoke" }),
    "--output",
    agentToken,
  ]);
  const mcp = await McpSession.start(join(bin, "shepherd-mcp"), url, agentToken);
  try {
    assert.equal((await mcp.toolNames()).length, 40);
    const task = await mcp.ok("shepherd_get_task", { project_id: P, task_id: T });
    assert.equal(task.id, T);
  } finally {
    assert.equal(await mcp.close(), 0);
  }
}

try {
  await uiServesEveryAsset();
  console.log("ok ui_serves_every_asset");
  await ownerSignsIn(ownerToken);
  console.log("ok owner_signs_in");
  const { P, T } = cliBuildsHierarchy();
  console.log("ok cli_builds_hierarchy");
  await mcpReadsTask(P, T);
  console.log("ok mcp_reads_task");
  writeFileSync(arg("record"), P);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
