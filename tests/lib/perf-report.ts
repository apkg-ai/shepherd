/** Joins one performance run's parts into results.json and summary.md with the runner's specs. */
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import os from "node:os";
import { join } from "node:path";

import type { Json } from "./perf-http.ts";

// From the repository root, so rustup reports the pinned toolchain that built the binaries.
function command(root: string, program: string, args: string[]): string {
  const result = spawnSync(program, args, { cwd: root, encoding: "utf8" });
  return result.status === 0 ? result.stdout.trim() : "unavailable";
}

function rotational(): Record<string, string> {
  const disks: Record<string, string> = {};
  if (!existsSync("/sys/block")) return disks;
  for (const name of readdirSync("/sys/block")) {
    if (/^(loop|ram|zram)/.test(name)) continue;
    const flag = join("/sys/block", name, "queue", "rotational");
    if (existsSync(flag)) disks[name] = readFileSync(flag, "utf8").trim() === "1" ? "hdd" : "ssd";
  }
  return disks;
}

export function runner(root: string): Json {
  return {
    os: `${os.type()} ${os.release()} ${os.arch()}`,
    cpu: os.cpus()[0]?.model ?? "unknown",
    cpus: os.availableParallelism(),
    memory_gib: Math.round((os.totalmem() / 2 ** 30) * 10) / 10,
    disks: rotational(),
    node: process.version,
    rust: command(root, "rustc", ["--version"]),
    commit: command(root, "git", ["rev-parse", "HEAD"]),
    ci_runner: process.env["RUNNER_NAME"] ?? null,
  };
}

function part(dir: string, name: string): Json | null {
  const path = join(dir, name);
  return existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : null;
}

/** Writes results.json and summary.md from the parts in `dir`; returns whether every gate passed. */
export function report(root: string, dir: string, exitCodes: Record<string, number>): boolean {
  const api = part(dir, "api.json");
  const graph = part(dir, "graph.json");
  const invariants = part(dir, "invariants.json");
  const passed = Object.values(exitCodes).every((code) => code === 0);
  const results = { passed, exit_codes: exitCodes, runner: runner(root), api, graph, invariants };
  writeFileSync(join(dir, "results.json"), `${JSON.stringify(results, null, 2)}\n`);

  const lines = [
    `# Performance ${passed ? "passed" : "FAILED"}`,
    "",
    `Runner: ${results.runner.cpu}, ${results.runner.cpus} CPUs, ${results.runner.memory_gib} GiB, ${results.runner.os}, disks ${JSON.stringify(results.runner.disks)}; Node ${results.runner.node}; ${results.runner.rust}; commit ${results.runner.commit}.`,
    "",
  ];
  if (api) {
    lines.push(
      `Envelope: ${api["envelope"].projects} projects × ${api["envelope"].tasks_per_project} tasks, ${api["envelope"].agents} agents. Budget: p95 ≤ ${api["budget_ms"]} ms after ${api["warmup"]} warmups.`,
      "",
      "| Operation | Measured | p50 ms | p95 ms | p99 ms | Max ms |",
      "| --- | --- | --- | --- | --- | --- |",
      ...Object.entries(api["operations"] as Record<string, Json>).map(
        ([op, s]) =>
          `| ${op} | ${s["count"]} | ${s["p50"]} | ${s["p95"]} | ${s["p99"]} | ${s["max"]} |`,
      ),
      "",
      `Activity: ${JSON.stringify(api["activity"])}. Seeding: ${JSON.stringify(api["seeding_ms"])}.`,
      "",
    );
  }
  if (graph) {
    lines.push(
      "First content, first node and interactive are milliseconds since navigation; interactive is the first node's panel focused after Enter. Longest task is the longest main-thread task, in milliseconds.",
      "",
      "| Graph run | First content | First node | Interactive | Longest task |",
      "| --- | --- | --- | --- | --- |",
      ...(graph["runs"] as Json[]).map(
        (r, i) =>
          `| ${i + 1} | ${Math.round(r["firstContent"])} | ${Math.round(r["firstNode"])} | ${Math.round(r["panel"])} | ${Math.round(r["longest"])} |`,
      ),
      "",
    );
  }
  if (invariants) lines.push(`Invariants: ${JSON.stringify(invariants["violations"])}.`, "");
  lines.push(`Exit codes: ${JSON.stringify(exitCodes)}.`, "");
  writeFileSync(join(dir, "summary.md"), lines.join("\n"));
  return passed;
}
