import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get, post } from "./helpers/api";
import { createAgent } from "./helpers/seed";

// Owner-created tasks start open, so only the agent's task lands in the proposal gate.
async function seedAttention(name: string) {
  const project = await post("/api/v1/projects", { name });
  const projectId = project.id as string;
  const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: `${name} goal` });
  const epic = await post(`/api/v1/projects/${projectId}/epics`, {
    goal_id: goal.id,
    title: `${name} epic`,
  });

  const blocked = await post(`/api/v1/projects/${projectId}/tasks`, {
    epic_id: epic.id,
    title: `${name} blocked task`,
    type_key: "code",
  });
  const blockedNow = await get(`/api/v1/projects/${projectId}/tasks/${blocked.id}`);
  await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${blocked.id}/block`,
    { reason: "Waiting on the art pass" },
    { ifMatch: blockedNow.revision },
  );

  const claimed = await post(`/api/v1/projects/${projectId}/tasks`, {
    epic_id: epic.id,
    title: `${name} claimed task`,
    type_key: "code",
  });
  const claimedNow = await get(`/api/v1/projects/${projectId}/tasks/${claimed.id}`);
  await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${claimed.id}/claims`,
    { phase: "execute" },
    { ifMatch: claimedNow.revision },
  );

  const agent = await createAgent(`${name} proposer`);
  const proposed = await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks`,
    { epic_id: epic.id, title: `${name} proposed task`, type_key: "code" },
    { token: agent.token },
  );

  return { projectId, proposed, blocked, claimed };
}

test.describe("project overview needs attention", () => {
  test("shows waiting, blocked and in-progress rows side by side at 1440 px", async ({ page }) => {
    const { projectId, proposed, blocked, claimed } = await seedAttention("Attention Wide");
    await page.setViewportSize({ width: 1440, height: 900 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    const region = page.getByRole("region", { name: "Needs attention" });
    await expect(region.getByRole("heading", { name: "Waiting for you (1)" })).toBeVisible();
    await expect(region.getByRole("heading", { name: "Blocked (1)" })).toBeVisible();
    await expect(region.getByRole("heading", { name: "In progress (1)" })).toBeVisible();
    await expect(region.getByRole("link", { name: proposed.title })).toBeVisible();
    await expect(region.getByRole("link", { name: blocked.title })).toBeVisible();
    await expect(region.getByRole("link", { name: claimed.title })).toBeVisible();

    const tops = await region
      .getByRole("heading", { level: 4 })
      .evaluateAll((headings) => headings.map((el) => el.getBoundingClientRect().top));
    expect(tops).toHaveLength(3);
    expect(Math.max(...tops) - Math.min(...tops)).toBeLessThanOrEqual(2);
  });

  test("opens on the tree without the graph bundle, and the graph view survives a reload", async ({
    page,
  }) => {
    const { projectId } = await seedAttention("Attention Views");
    await login(page);
    const scripts: string[] = [];
    page.on("request", (request) => {
      if (request.resourceType() === "script") scripts.push(request.url());
    });
    await page.goto(`/#/projects/${projectId}`);

    await expect(page.getByRole("group", { name: "Tree view" })).toBeVisible();
    await expect(page.getByTestId("graph-canvas")).toHaveCount(0);
    // No graph chunk (ProjectGraphView, GraphScreen or their shared GraphActions
    // vendor chunk) may load while the tree is showing.
    const graphChunk = /ProjectGraphView|GraphScreen|GraphActions/;
    expect(scripts.some((url) => graphChunk.test(url))).toBe(false);

    await page
      .getByRole("group", { name: "View", exact: true })
      .getByRole("button", { name: "Graph", exact: true })
      .click();
    await expect(page.getByTestId("graph-canvas")).toBeVisible();
    expect(page.url()).toContain("view=graph");

    await page.reload();
    await expect(page.getByTestId("graph-canvas")).toBeVisible();
    expect(page.url()).toContain("view=graph");
  });

  test("the overview with attention rows fits a 320 px window", async ({ page }) => {
    const { projectId, proposed, blocked, claimed } = await seedAttention("Attention Narrow");
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    const region = page.getByRole("region", { name: "Needs attention" });
    await expect(region.getByRole("link", { name: proposed.title })).toBeVisible();
    await expect(region.getByRole("link", { name: blocked.title })).toBeVisible();
    await expect(region.getByRole("link", { name: claimed.title })).toBeVisible();
    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });

  test("an expanded goal's epic nodes count tasks, not epics", async ({ page }) => {
    const project = await post("/api/v1/projects", {
      name: "Attention Graph Units",
      // Memory off: the node text below counts one task.
      settings: {
        proposal_gate: true,
        planning_required: false,
        plan_review: "human",
        work_review: "human",
        memory: false,
      },
    });
    const projectId = project.id as string;
    const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: "Graph Units goal" });
    const epic = await post(`/api/v1/projects/${projectId}/epics`, {
      goal_id: goal.id,
      title: "Graph Units epic",
    });
    await post(`/api/v1/projects/${projectId}/tasks`, {
      epic_id: epic.id,
      title: "Graph Units task",
      type_key: "code",
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}?view=graph`);
    await page.getByRole("button", { name: "Show epics" }).click();

    // The goal group node counts epics; the expanded epic node counts its tasks.
    const node = page.getByTestId(`graph-node-${epic.id}`);
    await expect(node.getByText("0 of 1 task done")).toBeVisible();
  });

  test("the tree row shows a long goal title in full at 320 px", async ({ page }) => {
    const project = await post("/api/v1/projects", { name: "Attention Tree Title" });
    const projectId = project.id as string;
    const title = "Launch card payments for every region";
    await post(`/api/v1/projects/${projectId}/goals`, { title });
    await post(`/api/v1/projects/${projectId}/goals`, { title: "W".repeat(40) });

    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    const link = page.getByRole("link", { name: title });
    await expect(link).toBeVisible();
    // Not truncated: the link has real width and its content does not overflow it.
    const fits = await link.evaluate(
      (el) => el.clientWidth > 0 && el.scrollWidth <= el.clientWidth,
    );
    expect(fits).toBe(true);
    // An unbroken title wraps too, so the page never scrolls sideways.
    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });
});
