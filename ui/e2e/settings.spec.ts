import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { get, post } from "./helpers/api";
import { seedTask } from "./helpers/seed";

test("a default edit leaves the existing task's policy alone and applies to new tasks", async ({
  page,
}) => {
  const { projectId, epicId, task } = await seedTask("Defaults Edit");
  const before = await get(`/api/v1/projects/${projectId}/tasks/${task.id}`);
  const next = before.work_review === "agent" ? "human" : "agent";
  const label = next === "agent" ? "Agent" : "Human";

  await login(page);
  await page.goto(`/#/projects/${projectId}/settings`);
  await page.getByLabel("Work review").selectOption({ label });
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Changes saved." })).toBeVisible();

  const after = await get(`/api/v1/projects/${projectId}/tasks/${task.id}`);
  expect(after.revision).toBe(before.revision);
  expect(after.work_review).toBe(before.work_review);
  expect((await get(`/api/v1/projects/${projectId}`)).settings.work_review).toBe(next);

  await page.goto(`/#/projects/${projectId}/epics/${epicId}/tasks/new`);
  await expect(page.getByLabel("Work review")).toHaveValue(next);
});

test("a task type can be added, renamed and archived", async ({ page }) => {
  const project = await post("/api/v1/projects", { name: "Types Edit" });
  await login(page);
  await page.goto(`/#/projects/${project.id}/settings`);

  const create = page.getByRole("form", { name: "New task type" });
  await create.getByLabel("Key").fill("e2e_docs");
  await create.getByLabel("Label").fill("Docs");
  await create.getByRole("button", { name: "Add type" }).click();

  await page.getByRole("button", { name: "Rename Docs (e2e_docs)" }).click();
  await page.getByLabel("New label for e2e_docs").fill("Documentation");
  await page.getByRole("button", { name: "Save", exact: true }).click();

  const archive = page.getByRole("button", { name: "Archive Documentation (e2e_docs)" });
  await archive.click();
  const dialog = page.getByRole("dialog", { name: "Archive the Documentation type?" });
  await dialog.getByRole("button", { name: "Archive" }).click();
  await expect(dialog).toBeHidden();
  await expect(archive).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Archive Documentation (documentation)" }),
  ).toBeVisible();

  const types = await get(`/api/v1/projects/${project.id}/task-types?include_archived=true`);
  const docs = types.items.find((type: { key: string }) => type.key === "e2e_docs");
  expect(docs).toMatchObject({ label: "Documentation", archived: true });
});

test("an exported project imports as a copy with new ids", async ({ page }, testInfo) => {
  const project = await post("/api/v1/projects", { name: "Round Trip" });
  await post(`/api/v1/projects/${project.id}/goals`, { title: "Round trip goal" });
  await login(page);
  await page.goto(`/#/projects/${project.id}/settings`);

  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download export" }).click();
  const file = testInfo.outputPath((await download).suggestedFilename());
  await (await download).saveAs(file);
  expect(file).toMatch(/round-trip\.json$/);

  await page.goto("/#/");
  await page.getByRole("button", { name: "Import project" }).first().click();
  const dialog = page.getByRole("dialog", { name: "Import a project" });
  await dialog.getByLabel("Export file").setInputFiles(file);
  await dialog.getByRole("button", { name: "Import" }).click();
  await expect(dialog.getByRole("status")).toContainText("The project was imported.");
  await dialog.getByRole("link", { name: "Open the imported project" }).click();

  await expect(page.getByRole("heading", { name: "Round Trip", level: 2 })).toBeVisible();
  const copyId = /#\/projects\/([^/?]+)/.exec(page.url())![1]!;
  expect(copyId).not.toBe(project.id);
  const goals = await get(`/api/v1/projects/${copyId}/goals`);
  expect(goals.items.map((goal: { title: string }) => goal.title)).toEqual(["Round trip goal"]);
});

test("archiving a project with no open work makes it read-only", async ({ page }) => {
  const project = await post("/api/v1/projects", { name: "Archive Me" });
  await login(page);
  await page.goto(`/#/projects/${project.id}/settings`);

  await page.getByRole("button", { name: "Archive project…" }).click();
  const dialog = page.getByRole("dialog", { name: "Archive Archive Me?" });
  await dialog.getByRole("textbox").fill("Finished the experiment");
  await dialog.getByRole("button", { name: "Archive" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByText(/This project is archived/)).toBeVisible();
  await expect(page.getByLabel("Name")).toBeDisabled();
  await expect(page.getByRole("button", { name: "Save changes" })).toHaveCount(0);

  const listed = await get("/api/v1/projects?limit=200");
  expect(listed.items.map((p: { id: string }) => p.id)).not.toContain(project.id);
  expect((await get(`/api/v1/projects/${project.id}`)).archived).toBe(true);
});
