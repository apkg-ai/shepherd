import type { BrowserContext, Page, Route } from "@playwright/test";
import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get, post } from "./helpers/api";
import { agentSubmitsWork, createAgent } from "./helpers/seed";

async function seedEpic(name: string, taskTitles: string[]) {
  const project = await post("/api/v1/projects", {
    name,
    // Memory off: the graph text below counts the seeded tasks exactly.
    settings: {
      proposal_gate: true,
      planning_required: false,
      plan_review: "human",
      work_review: "human",
      memory: false,
    },
  });
  const goal = await post(`/api/v1/projects/${project.id}/goals`, { title: `${name} goal` });
  const epic = await post(`/api/v1/projects/${project.id}/epics`, {
    goal_id: goal.id,
    title: `${name} epic`,
  });
  const tasks = [];
  for (const title of taskTitles) {
    tasks.push(
      await post(`/api/v1/projects/${project.id}/tasks`, {
        epic_id: epic.id,
        title,
        type_key: "code",
        planning_required: false,
        work_review: "human",
      }),
    );
  }
  return { projectId: project.id as string, goalId: goal.id as string, epicId: epic.id, tasks };
}

async function claimExecution(projectId: string, taskId: string, token: string) {
  const task = await get(`/api/v1/projects/${projectId}/tasks/${taskId}`);
  return api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${taskId}/claims`,
    { phase: "execute" },
    { token, ifMatch: task.revision },
  );
}

const node = (page: Page, id: string) => page.locator(`.react-flow__node[data-id="${id}"]`);

/** Every node's on-canvas position, keyed by id. */
const positions = (page: Page) =>
  page.evaluate(() =>
    Object.fromEntries(
      [...document.querySelectorAll<HTMLElement>(".react-flow__node")].map((el) => [
        el.dataset["id"],
        el.style.transform,
      ]),
    ),
  );

test.describe("live updates", () => {
  test("an epic status change refreshes the open goal graph", async ({ page }) => {
    const { projectId, goalId, epicId, tasks } = await seedEpic("Live Goal", ["Live task"]);
    const agent = await createAgent("live goal agent");
    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);
    await expect(node(page, epicId)).toContainText("Open");

    await claimExecution(projectId, tasks[0].id, agent.token);

    await expect(node(page, epicId)).toContainText("Active");
  });

  test("a task dependency added elsewhere appears in the open epic graph", async ({ page }) => {
    const { projectId, epicId, tasks } = await seedEpic("Live Edge", ["First", "Second"]);
    await login(page);
    await page.goto(`/#/projects/${projectId}/epics/${epicId}`);
    await expect(node(page, tasks[1].id)).toBeVisible();

    const dependency = await post(`/api/v1/projects/${projectId}/dependencies`, {
      level: "task",
      dependent_id: tasks[1].id,
      prerequisite_id: tasks[0].id,
    });

    await expect(page.getByTestId(`rf__edge-${dependency.id}`)).toBeAttached();
  });

  test("a claim refreshes the selected task's panel without moving any node", async ({ page }) => {
    const { projectId, epicId, tasks } = await seedEpic("Live Claim", ["Base", "Left", "Right"]);
    for (const dependent of [tasks[1], tasks[2]]) {
      await post(`/api/v1/projects/${projectId}/dependencies`, {
        level: "task",
        dependent_id: dependent.id,
        prerequisite_id: tasks[0].id,
      });
    }
    const agent = await createAgent("live claim agent");
    await login(page);
    await page.goto(`/#/projects/${projectId}/epics/${epicId}`);
    await node(page, tasks[0].id).click();
    const panel = page.getByRole("complementary", { name: "Selected item details" });
    await expect(panel).toContainText("Open");
    const before = await positions(page);

    await claimExecution(projectId, tasks[0].id, agent.token);

    await expect(panel).toContainText("Active");
    await expect(node(page, tasks[0].id)).toContainText("Active");
    expect(await positions(page)).toEqual(before);
  });
});

/** Records each page's event streams and the last event id it saw. */
async function watchStreams(context: BrowserContext) {
  await context.addInitScript(() => {
    const Native = window.EventSource;
    const streams: EventSource[] = [];
    Object.assign(window, { __streams: streams });
    window.EventSource = class extends Native {
      constructor(url: string | URL, init?: EventSourceInit) {
        super(url, init);
        streams.push(this);
        this.addEventListener("change", (event) =>
          Object.assign(window, { __lastEventId: (event as MessageEvent).lastEventId }),
        );
      }
    };
  });
}

const lastEventId = (page: Page) =>
  page.waitForFunction(() => (window as unknown as { __lastEventId?: string }).__lastEventId);

const dropStream = (page: Page) =>
  page.evaluate(() =>
    (window as unknown as { __streams: EventSource[] }).__streams
      .at(-1)!
      .dispatchEvent(new Event("error")),
  );

test("after a dropped connection each page catches up from its last event and keeps an unsaved draft", async ({
  context,
}) => {
  const { projectId, epicId, tasks } = await seedEpic("Live Resume", ["Parser", "Lexer"]);
  const note = await post(`/api/v1/projects/${projectId}/documents`, {
    owner_kind: "project",
    owner_id: projectId,
    kind: "note",
    title: "Resume note",
    body: "Original body.",
    links: [],
  });
  const agent = await createAgent("live resume agent");
  await watchStreams(context);
  const held: Route[] = [];
  let release = false;
  await context.route(
    (url) => url.pathname.endsWith("/events") && url.searchParams.has("after"),
    (route) => (release ? route.continue() : void held.push(route)),
  );

  const graph = await context.newPage();
  await login(graph);
  await graph.goto(`/#/projects/${projectId}/epics/${epicId}`);
  const queue = await context.newPage();
  await queue.goto(`/#/projects/${projectId}/review?tab=work`);
  const editor = await context.newPage();
  await editor.goto(`/#/projects/${projectId}/documents/${note.id}/edit`);
  const body = editor.getByRole("textbox", { name: "Body" });
  await body.fill("Original body. My unsaved paragraph.");
  await expect(graph.getByText("0 of 2")).toBeVisible();
  await expect(queue.getByRole("tabpanel")).toBeVisible();

  await post(`/api/v1/projects/${projectId}/goals`, { title: "Cursor goal" });
  const pages = [graph, queue, editor];
  const cursors = await Promise.all(pages.map(async (p) => (await lastEventId(p)).jsonValue()));
  await Promise.all(pages.map(dropStream));
  await expect(graph.getByRole("status").filter({ hasText: "Reconnecting" })).toBeVisible();

  const added = await post(`/api/v1/projects/${projectId}/tasks`, {
    epic_id: epicId,
    title: "Formatter",
    type_key: "code",
  });
  await agentSubmitsWork(projectId, tasks[0].id, agent.token);
  const current = await get(`/api/v1/projects/${projectId}/documents/${note.id}`);
  await api(
    "POST",
    `/api/v1/projects/${projectId}/documents/${note.id}/revisions`,
    { body: "Their body.", links: [] },
    { ifMatch: current.revision },
  );
  await expect.poll(() => held.length, { timeout: 10_000 }).toBe(3);
  await graph.waitForTimeout(1_500);
  await expect(graph.getByText("0 of 2")).toBeVisible();

  release = true;
  const resumed = held.map((route) => new URL(route.request().url()).searchParams.get("after"));
  expect(resumed.sort()).toEqual([...cursors].sort());
  await Promise.all(held.map((route) => route.continue()));

  await expect(graph.getByText("0 of 3")).toBeVisible();
  await expect(node(graph, added.id)).toBeVisible();
  await expect(graph.getByText(/Reconnecting/)).toBeHidden();
  await expect(
    queue.getByRole("tabpanel").getByRole("link", { name: new RegExp(tasks[0].title) }),
  ).toBeVisible();
  await expect(body).toHaveValue("Original body. My unsaved paragraph.");
  await editor.getByRole("button", { name: "Save revision" }).click();
  const conflict = editor.getByRole("region", { name: "A newer revision was saved" });
  await expect(conflict).toContainText("Original body. My unsaved paragraph.");
  await expect(conflict).toContainText("Their body.");
});
