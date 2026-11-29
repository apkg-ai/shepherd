import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { post } from "./helpers/api";

test("a browser claim can be released, reclaimed and reported, holding its token in memory", async ({
  page,
}) => {
  const project = await post("/api/v1/projects", { name: "Lease Test" });
  const goal = await post(`/api/v1/projects/${project.id}/goals`, { title: "Lease Goal" });
  const epic = await post(`/api/v1/projects/${project.id}/epics`, {
    goal_id: goal.id,
    title: "Lease Epic",
  });
  const task = await post(`/api/v1/projects/${project.id}/tasks`, {
    epic_id: epic.id,
    title: "Lease Task",
    type_key: "code",
  });
  const consoleErrors: string[] = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });

  await login(page);
  await page.goto(`/#/projects/${project.id}/tasks/${task.id}`);
  const held = page.getByText(/You hold the execution claim until/);

  await page.getByRole("button", { name: "Claim execution" }).click();
  await expect(held).toBeVisible();
  await page.getByRole("button", { name: "Release" }).click();
  await expect(held).toBeHidden();

  await page.getByRole("button", { name: "Claim execution" }).click();
  await expect(held).toBeVisible();
  const stored = await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
  expect(stored).not.toMatch(/lease/i);

  await page.getByRole("button", { name: "Report failure" }).click();
  const dialog = page.getByRole("dialog", { name: "Report failure" });
  await dialog.getByLabel("Summary").fill("Could not finish");
  await dialog.getByLabel("Failure reason").fill("Requirements unclear");
  await dialog.getByRole("button", { name: "Submit report" }).click();
  await expect(dialog).toBeHidden();
  await expect(held).toBeHidden();

  await page.getByRole("button", { name: "Claim execution" }).click();
  await expect(held).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Lease Task" })).toBeVisible();
  await expect(held).toBeHidden();

  expect(consoleErrors).toEqual([]);
});
