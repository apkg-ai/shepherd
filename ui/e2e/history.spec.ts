import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get, post } from "./helpers/api";

/** A project whose one task, "Warm the cache", is blocked — so history names it. */
async function seedBlockedTask(name: string) {
  const project = await post("/api/v1/projects", { name });
  const projectId = project.id as string;
  const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: `${name} goal` });
  const epic = await post(`/api/v1/projects/${projectId}/epics`, {
    goal_id: goal.id,
    title: `${name} epic`,
  });
  const task = await post(`/api/v1/projects/${projectId}/tasks`, {
    epic_id: epic.id,
    title: "Warm the cache",
    type_key: "code",
  });
  const current = await get(`/api/v1/projects/${projectId}/tasks/${task.id}`);
  await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${task.id}/block`,
    { reason: "Waiting on the art pass" },
    { ifMatch: current.revision },
  );
  return { projectId, epicId: epic.id as string, taskId: task.id as string };
}

test.describe("project history", () => {
  test("rows name what changed, link it, and keep the filter in the URL", async ({ page }) => {
    const { projectId, taskId } = await seedBlockedTask("History Wide");
    await page.setViewportSize({ width: 1440, height: 900 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/history`);

    const region = page.getByRole("region", { name: "Changes" });
    // The real clock can cross midnight, so the day heading's text is not asserted.
    const dayHeading = region.getByRole("heading", { level: 3 }).first();
    await expect(dayHeading).toBeVisible();
    const list = region.getByRole("list", { name: (await dayHeading.textContent()) ?? "" });
    const row = list.getByRole("listitem").filter({ hasText: "Task blocked" });
    await expect(row).toBeVisible();
    const subject = row.getByRole("link", { name: "Warm the cache" });
    await expect(subject).toHaveAttribute(
      "href",
      new RegExp(`/projects/${projectId}/tasks/${taskId}$`),
    );

    await subject.click();
    await expect(page).toHaveURL(new RegExp(`/projects/${projectId}/tasks/${taskId}$`));

    await page.goto(`/#/projects/${projectId}/history`);
    await page.getByLabel("Show").selectOption("settings");
    await expect(page).toHaveURL(new RegExp(`\\?kind=settings$`));
    await expect(page.getByText("Task blocked")).toHaveCount(0);

    await page.reload();
    await expect(page).toHaveURL(new RegExp(`\\?kind=settings$`));
    await expect(page.getByLabel("Show")).toHaveValue("settings");
    await expect(page.getByText("Task blocked")).toHaveCount(0);
  });

  test("the history page fits a 320 px window", async ({ page }) => {
    const { projectId, epicId } = await seedBlockedTask("History Narrow");
    // An unbroken word must wrap inside its row instead of widening the page.
    const longTitle = "W".repeat(40);
    await post(`/api/v1/projects/${projectId}/tasks`, {
      epic_id: epicId,
      title: longTitle,
      type_key: "code",
    });
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/history`);

    const region = page.getByRole("region", { name: "Changes" });
    await expect(region.getByText("Task blocked")).toBeVisible();
    await expect(region.getByText(longTitle)).toBeVisible();
    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });
});
