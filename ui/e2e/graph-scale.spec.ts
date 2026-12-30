import { writeFileSync } from "node:fs";
import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { post } from "./helpers/api";

async function inBatches<T>(count: number, size: number, make: (i: number) => Promise<T>) {
  const out: T[] = [];
  for (let start = 0; start < count; start += size) {
    const batch = Array.from({ length: Math.min(size, count - start) }, (_, k) => make(start + k));
    out.push(...(await Promise.all(batch)));
  }
  return out;
}

/** `half` prerequisites and `half` dependents, each dependent on `fanIn` prerequisites. */
async function seedGraph(name: string, half: number, fanIn: number) {
  const project = await post("/api/v1/projects", {
    name,
    // Memory off: a memory task would take the maximum graph past its 2,000-node limit.
    settings: {
      proposal_gate: true,
      planning_required: false,
      plan_review: "human",
      work_review: "human",
      memory: false,
    },
  });
  const goal = await post(`/api/v1/projects/${project.id}/goals`, { title: "Scale Goal" });
  const epic = await post(`/api/v1/projects/${project.id}/epics`, {
    goal_id: goal.id,
    title: "Scale Epic",
  });
  const task = (i: number) =>
    post(`/api/v1/projects/${project.id}/tasks`, {
      epic_id: epic.id,
      title: `Scale task ${String(i).padStart(4, "0")}`,
      type_key: "code",
    }).then((t: { id: string }) => t.id);
  const ids = await inBatches(half * 2, 16, task);
  await inBatches(half * fanIn, 16, (n) => {
    const dependent = Math.floor(n / fanIn);
    const k = n % fanIn;
    return post(`/api/v1/projects/${project.id}/dependencies`, {
      level: "task",
      dependent_id: ids[half + dependent],
      prerequisite_id: ids[(dependent * fanIn + k * 251) % half],
    });
  });
  return { projectId: project.id as string, epicId: epic.id as string };
}

declare global {
  interface Window {
    __perf: { firstContent?: number; firstNode?: number; longest: number; tasks: number[][] };
  }
}

test("a graph above the inline limit lays out in a worker the CSP allows", async ({ page }) => {
  const { projectId, epicId } = await seedGraph("Worker Layout", 60, 1);
  const consoleErrors: string[] = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  const workers: string[] = [];
  page.on("worker", (worker) => workers.push(worker.url()));

  await login(page);
  await page.goto(`/#/projects/${projectId}/epics/${epicId}`);

  await expect(page.locator(".react-flow__node-graphNode").first()).toBeVisible();
  await expect(page.getByText("Laying out the graph…")).toBeHidden();
  expect(workers).toEqual([expect.stringMatching(/dagreLayout\.worker/)]);
  expect(consoleErrors).toEqual([]);
});

// Opt-in measurement: SHEPHERD_PERF=1 scripts/playwright-e2e.sh e2e/graph-scale.spec.ts, or
// scripts/performance-v1.sh, which sets SHEPHERD_PERF_OUT to keep the runs.
test("the maximum graph stays interactive", async ({ browser }) => {
  test.skip(!process.env["SHEPHERD_PERF"], "set SHEPHERD_PERF=1 to measure the maximum graph");
  test.setTimeout(600_000);
  // The audit fixture: 1,000 prerequisites and 1,000 dependents with four prerequisites each.
  const { projectId, epicId } = await seedGraph("Graph Scale", 1_000, 4);
  const runs = [];

  for (let run = 0; run < 3; run++) {
    const page = await browser.newPage();
    await page.addInitScript(() => {
      window.__perf = { longest: 0, tasks: [] };
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          window.__perf.longest = Math.max(window.__perf.longest, entry.duration);
          window.__perf.tasks.push([Math.round(entry.startTime), Math.round(entry.duration)]);
        }
      }).observe({ type: "longtask", buffered: true });
      const milestones = new MutationObserver(() => {
        const now = performance.now();
        const node = document.querySelector(".react-flow__node-graphNode");
        if (
          !window.__perf.firstContent &&
          (node || document.querySelector('main li a[href*="/tasks/"]'))
        )
          window.__perf.firstContent = now;
        if (!window.__perf.firstNode && node) window.__perf.firstNode = now;
        if (window.__perf.firstNode) milestones.disconnect();
      });
      milestones.observe(document, { subtree: true, childList: true });
    });
    await login(page);
    await page.goto(`/#/projects/${projectId}/epics/${epicId}`);

    // Native queries only: Playwright's selector engine walking thousands of edges would itself
    // occupy the main thread being measured.
    await page.waitForFunction(() => window.__perf.firstNode);
    await page.evaluate(() =>
      document.querySelector<HTMLElement>(".react-flow__node-graphNode")!.focus(),
    );
    await page.keyboard.press("Enter");
    const panel = await page.evaluate(
      () =>
        new Promise<number>((resolve) => {
          const check = () =>
            document.activeElement?.matches('aside[aria-label="Selected item details"]')
              ? resolve(performance.now())
              : requestAnimationFrame(check);
          check();
        }),
    );
    const perf = await page.evaluate(() => window.__perf);
    runs.push({ ...perf, panel });
    await page.close();
  }

  const round = (ms?: number) => (ms === undefined ? "-" : Math.round(ms));
  console.log("run | first content ms | first node ms | interactive ms | longest task ms");
  runs.forEach((r) => console.log("long tasks [start, ms]:", JSON.stringify(r.tasks)));
  runs.forEach((r, i) =>
    console.log(
      `${i + 1} | ${round(r.firstContent)} | ${round(r.firstNode)} | ${round(r.panel)} | ${round(r.longest)}`,
    ),
  );
  const out = process.env["SHEPHERD_PERF_OUT"];
  if (out) writeFileSync(out, `${JSON.stringify({ nodes: 2_000, edges: 4_000, runs }, null, 2)}\n`);
  // Since navigation: the first node answered Enter by focusing its panel.
  for (const r of runs) {
    expect(r.panel).toBeLessThan(2_000);
    expect(r.longest).toBeLessThan(200);
  }
});
