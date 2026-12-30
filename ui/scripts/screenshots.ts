/** Shoots every UI route against the demo workspace; run through scripts/demo.sh --screenshots DIR. */
import { mkdirSync } from "node:fs";
import { chromium, type Browser, type BrowserContext, type Page } from "@playwright/test";
import { routes, TASK_TITLES, type DemoIds, type Route } from "./routes.ts";

function env(name: string): string {
  const value = process.env[name];
  if (value === undefined)
    throw new Error(`${name} must be set; run through scripts/demo.sh --screenshots DIR`);
  return value;
}

const BASE = env("BASE");
const OWNER_TOKEN = env("OWNER_TOKEN");
const OUT = env("OUT");

const WAIT_TIMEOUT = 10_000;

/** Empty-state titles a graph route can settle on instead of rendering nodes. */
const EMPTY_TITLES = ["No tasks yet", "No epics yet", "No items to display"];

interface Problem {
  route: string;
  width: number;
  detail: string;
}

interface Shooter {
  page: Page;
  label: { route: string; width: number };
}

const P = (id: string) => `/api/v1/projects/${id}`;

async function get(path: string): Promise<Record<string, any>> {
  const res = await fetch(`${BASE}${path}`, {
    headers: { Authorization: `Bearer ${OWNER_TOKEN}` },
  });
  if (!res.ok) throw new Error(`GET ${path}: ${res.status} ${await res.text()}`);
  return (await res.json()) as Record<string, any>;
}

function items(page: Record<string, any>): Record<string, any>[] {
  return (page.items ?? []) as Record<string, any>[];
}

function missing(what: string): Error {
  return new Error(`demo data missing: ${what} — run scripts/demo.sh first`);
}

async function lookupIds(): Promise<DemoIds> {
  const project = items(await get("/api/v1/projects?limit=200")).find(
    (p) => p.name === "Payments platform",
  );
  if (!project) throw missing('no project named "Payments platform"');
  const p = project.id as string;

  const byTitle = new Map(
    items(await get(`${P(p)}/tasks?limit=200&include_archived=true`)).map((t) => [
      t.title as string,
      t.id as string,
    ]),
  );
  const tasks: Record<string, string> = {};
  for (const [key, title] of Object.entries(TASK_TITLES)) {
    const id = byTitle.get(title);
    if (id === undefined) throw missing(`no task titled "${title}"`);
    tasks[key] = id;
  }

  const goal = items(await get(`${P(p)}/goals?limit=200`)).find(
    (g) => g.title === "Launch card payments",
  );
  if (!goal) throw missing('no goal titled "Launch card payments"');

  const epics = items(await get(`${P(p)}/epics?limit=200&include_archived=true`));
  const epic = epics.find((e) => e.title === "Card tokenization");
  if (!epic) throw missing('no epic titled "Card tokenization"');
  const learningsEpic = epics.find((e) => e.title === "Refunds");
  if (!learningsEpic) throw missing('no epic titled "Refunds"');
  const proposedEpic = epics.find((e) => e.title === "Edge caching for static assets");
  if (!proposedEpic) throw missing('no epic titled "Edge caching for static assets"');

  const brief = items(await get(`${P(p)}/documents?kind=brief&limit=200`)).find(
    (d) => d.owner_kind === "project",
  );
  if (!brief) throw missing("no project brief document");

  const pendingPlan = items(
    await get(`${P(p)}/submissions?task_id=${tasks.planPending}&status=pending`),
  )[0];
  if (!pendingPlan) throw missing(`no pending plan submission on "${TASK_TITLES.planPending}"`);
  const pendingWork = items(
    await get(`${P(p)}/submissions?task_id=${tasks.workPending}&status=pending`),
  )[0];
  if (!pendingWork) throw missing(`no pending work submission on "${TASK_TITLES.workPending}"`);

  return {
    project: p,
    goal: goal.id as string,
    epic: epic.id as string,
    learningsEpic: learningsEpic.id as string,
    proposedEpic: proposedEpic.id as string,
    brief: brief.id as string,
    tasks,
    pendingPlan: pendingPlan.id as string,
    pendingWork: pendingWork.id as string,
  };
}

async function signedContext(
  browser: Browser,
  width: number,
  height: number,
  dark = false,
): Promise<BrowserContext> {
  const context = await browser.newContext({
    viewport: { width, height },
    colorScheme: dark ? "dark" : "light",
  });
  const res = await context.request.post(`${BASE}/api/v1/session`, {
    data: { owner_token: OWNER_TOKEN },
  });
  if (!res.ok()) throw new Error(`sign-in failed: ${res.status()} ${await res.text()}`);
  return context;
}

function shooter(page: Page, problems: Problem[]): Shooter {
  const s: Shooter = { page, label: { route: "", width: 0 } };
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      problems.push({ ...s.label, detail: `console.error: ${msg.text()}` });
    }
  });
  page.on("pageerror", (err) => problems.push({ ...s.label, detail: `pageerror: ${err.message}` }));
  return s;
}

async function settle(s: Shooter, route: Route, problems: Problem[]): Promise<void> {
  const giveUp = async (what: string, wait: Promise<unknown>) => {
    try {
      await wait;
    } catch {
      problems.push({ ...s.label, detail: `wait gave up: ${what}` });
    }
  };
  await giveUp(
    "#root mount",
    s.page.locator("#root > *").first().waitFor({ state: "attached", timeout: WAIT_TIMEOUT }),
  );
  await giveUp(
    "Loading… gone",
    s.page.waitForFunction(() => !document.body.innerText.includes("Loading…"), undefined, {
      timeout: WAIT_TIMEOUT,
    }),
  );
  if (route.graph) {
    await giveUp(
      "graph settled",
      (async () => {
        await s.page.waitForFunction(
          () => !document.body.innerText.includes("Laying out the graph…"),
          undefined,
          { timeout: WAIT_TIMEOUT },
        );
        await s.page.waitForFunction(
          (titles: string[]) =>
            document.querySelector(".react-flow__node") !== null ||
            titles.some((title) => document.body.innerText.includes(title)),
          EMPTY_TITLES,
          { timeout: WAIT_TIMEOUT },
        );
      })(),
    );
  }
  await s.page.waitForTimeout(300);
}

async function shoot(
  s: Shooter,
  route: Route,
  width: number,
  suffix: string,
  problems: Problem[],
  counter: { shots: number },
): Promise<void> {
  s.label.route = route.name;
  s.label.width = width;
  await s.page.goto(`${BASE}/#${route.path}`);
  await settle(s, route, problems);
  if (!route.skipAlertCheck && (await s.page.locator('[role="alert"]:visible').count()) > 0) {
    problems.push({ ...s.label, detail: "shows an error alert" });
  }
  if (
    await s.page.evaluate(
      () => document.documentElement.scrollWidth > document.documentElement.clientWidth,
    )
  ) {
    problems.push({ ...s.label, detail: "horizontal overflow" });
  }
  await s.page.screenshot({ path: `${OUT}/${route.name}-${width}${suffix}.png`, fullPage: true });
  counter.shots += 1;
}

async function main(): Promise<void> {
  mkdirSync(OUT, { recursive: true });
  const table = routes(await lookupIds());
  const problems: Problem[] = [];
  const counter = { shots: 0 };
  const browser = await chromium.launch();
  try {
    const main1440 = shooter(await (await signedContext(browser, 1440, 900)).newPage(), problems);
    const wide1920 = shooter(await (await signedContext(browser, 1920, 1080)).newPage(), problems);
    const narrow320 = shooter(await (await signedContext(browser, 320, 800)).newPage(), problems);
    const dark1440 = shooter(
      await (await signedContext(browser, 1440, 900, true)).newPage(),
      problems,
    );
    const anon = shooter(
      await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage(),
      problems,
    );
    for (const route of table) {
      if (route.anon) {
        await shoot(anon, route, 1440, "", problems, counter);
        continue;
      }
      await shoot(main1440, route, 1440, "", problems, counter);
      if (route.wide) {
        await shoot(wide1920, route, 1920, "", problems, counter);
        await shoot(narrow320, route, 320, "", problems, counter);
      }
      if (route.dark) {
        await shoot(dark1440, route, 1440, "-dark", problems, counter);
      }
    }
  } finally {
    await browser.close();
  }
  console.log(`wrote ${counter.shots} screenshots to ${OUT}`);
  if (problems.length > 0) {
    for (const problem of problems) {
      console.error(`${problem.route} at ${problem.width}px: ${problem.detail}`);
    }
    process.exit(1);
  }
}

main().catch((e: unknown) => {
  console.error(e);
  process.exit(1);
});
