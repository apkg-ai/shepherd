import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get } from "./helpers/api";
import { createAgent, seedTask } from "./helpers/seed";

const baseURL = process.env["PLAYWRIGHT_BASE_URL"] ?? "http://127.0.0.1:7543";

const asAgent = (token: string) =>
  fetch(`${baseURL}/api/v1/projects`, { headers: { Authorization: `Bearer ${token}` } });

test("a new agent's token is shown once, works, and is kept nowhere after closing", async ({
  page,
}) => {
  await login(page);
  await page.goto("/#/settings/agents");
  await page.getByRole("button", { name: "New agent" }).first().click();
  const form = page.getByRole("dialog", { name: "New agent" });
  await form.getByLabel("Name").fill("e2e token agent");
  await form.getByRole("button", { name: "Issue token" }).click();

  const issued = page.getByRole("dialog", { name: "Copy the agent's token" });
  await expect(issued).toContainText("This is the only time the token for e2e token agent");
  const token = (await issued.getByLabel("Agent token").textContent())!.trim();
  expect(token.length).toBeGreaterThan(20);
  expect((await asAgent(token)).status).toBe(200);

  await issued.getByRole("button", { name: "I copied it" }).click();
  await expect(issued).toBeHidden();
  await expect(page.getByRole("list", { name: "Agents" })).toContainText("e2e token agent");
  expect(await page.content()).not.toContain(token);
  const stored = await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
  expect(stored).not.toContain(token);
});

test("revoking an agent frees its claimed task on every open page", async ({ context }) => {
  const { projectId, task } = await seedTask("Agent Revoke", { planning_required: false });
  const agent = await createAgent("e2e revoked agent");
  const current = await get(`/api/v1/projects/${projectId}/tasks/${task.id}`);
  await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${task.id}/claims`,
    { phase: "execute" },
    { token: agent.token, ifMatch: current.revision },
  );

  const taskPage = await context.newPage();
  await login(taskPage);
  await taskPage.goto(`/#/projects/${projectId}/tasks/${task.id}`);
  await expect(taskPage.getByRole("heading", { name: "Agent Revoke task" })).toBeVisible();
  const claim = taskPage.getByRole("button", { name: "Claim execution" });
  await expect(claim).toBeHidden();

  const agentsPage = await context.newPage();
  await agentsPage.goto("/#/settings/agents");
  await agentsPage.getByRole("button", { name: "Revoke e2e revoked agent" }).click();
  const dialog = agentsPage.getByRole("dialog", { name: "Revoke e2e revoked agent?" });
  await dialog.getByRole("textbox").fill("Token leaked in a log");
  await dialog.getByRole("button", { name: "Revoke" }).click();
  await expect(dialog).toBeHidden();
  const row = agentsPage.getByRole("listitem").filter({ hasText: "e2e revoked agent" });
  await expect(row).toContainText("Revoked");

  await expect(claim).toBeVisible();
  const claims = await get(`/api/v1/projects/${projectId}/claims?task_id=${task.id}`);
  expect(claims.items.map((c: { status: string }) => c.status)).toEqual(["revoked"]);
  expect((await asAgent(agent.token)).status).toBe(401);
});
