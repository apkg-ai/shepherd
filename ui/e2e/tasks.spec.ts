import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { post } from "./helpers/api";

/** A project with two epics, an extra task type and one task per epic. */
async function seedTasks(name: string) {
  const project = await post("/api/v1/projects", {
    name,
    // Memory off: the table counts below expect one task per epic.
    settings: {
      proposal_gate: true,
      planning_required: false,
      plan_review: "human",
      work_review: "human",
      memory: false,
    },
  });
  const projectId = project.id as string;
  const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: `${name} goal` });
  const epicA = await post(`/api/v1/projects/${projectId}/epics`, {
    goal_id: goal.id,
    title: `${name} epic A`,
  });
  const epicB = await post(`/api/v1/projects/${projectId}/epics`, {
    goal_id: goal.id,
    title: `${name} epic B`,
  });
  await post(`/api/v1/projects/${projectId}/task-types`, { key: "e2e_write", label: "Writing" });
  const taskA = await post(`/api/v1/projects/${projectId}/tasks`, {
    epic_id: epicA.id,
    title: `${name} parser task`,
    type_key: "code",
  });
  const taskB = await post(`/api/v1/projects/${projectId}/tasks`, {
    epic_id: epicB.id,
    title: `${name} docs task`,
    type_key: "e2e_write",
  });
  return { projectId, goal, epicA, epicB, taskA, taskB };
}

test.describe("project tasks page", () => {
  test("the sidebar link lists every task, and search and type filters survive a reload", async ({
    page,
  }) => {
    const { projectId } = await seedTasks("Tasks Page");
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    await page
      .getByRole("navigation", { name: "Project" })
      .getByRole("link", { name: "Tasks" })
      .click();
    await expect(page).toHaveURL(new RegExp(`/projects/${projectId}/tasks$`));
    await expect(page.getByRole("heading", { name: "Tasks" })).toBeVisible();
    const table = page.getByRole("table");
    await expect(table.getByRole("link", { name: "Tasks Page parser task" })).toBeVisible();
    await expect(table.getByRole("link", { name: "Tasks Page docs task" })).toBeVisible();

    await page.getByRole("searchbox", { name: "Search tasks" }).fill("parser");
    await expect(table.getByRole("link")).toHaveCount(1);
    await expect(table.getByRole("link", { name: "Tasks Page parser task" })).toBeVisible();
    await expect(page).toHaveURL(/q=parser/);

    await page.reload();
    await expect(page.getByRole("searchbox", { name: "Search tasks" })).toHaveValue("parser");
    await expect(page.getByRole("table").getByRole("link")).toHaveCount(1);

    await page.getByRole("searchbox", { name: "Search tasks" }).fill("");
    await expect(page.getByRole("table").getByRole("link")).toHaveCount(2);
    await page.getByRole("combobox", { name: "Type" }).selectOption({ label: "Writing" });
    await expect(page.getByRole("table").getByRole("link")).toHaveCount(1);
    await expect(
      page.getByRole("table").getByRole("link", { name: "Tasks Page docs task" }),
    ).toBeVisible();
    await expect(page).toHaveURL(/type=e2e_write/);
  });

  test("an epic filter narrows the rows, and a row opens the task with Tasks highlighted", async ({
    page,
  }) => {
    const { projectId, goal, epicB, taskB } = await seedTasks("Tasks Epic");
    await login(page);
    await page.goto(`/#/projects/${projectId}/tasks`);
    await expect(page.getByRole("heading", { name: "Tasks" })).toBeVisible();

    await page
      .getByRole("combobox", { name: "Epic" })
      .selectOption({ label: `${goal.title} › ${epicB.title}` });
    const table = page.getByRole("table");
    await expect(table.getByRole("link")).toHaveCount(1);
    await expect(table.getByRole("link", { name: "Tasks Epic docs task" })).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`epic=${epicB.id}`));

    await table.getByRole("link", { name: "Tasks Epic docs task" }).click();
    await expect(page).toHaveURL(new RegExp(`/projects/${projectId}/tasks/${taskB.id}`));
    await expect(page.getByRole("heading", { name: "Tasks Epic docs task" })).toBeVisible();
    const tasksLink = page
      .getByRole("navigation", { name: "Project" })
      .getByRole("link", { name: "Tasks" });
    await expect(tasksLink).toHaveAttribute("data-active", "true");
    await expect(tasksLink).not.toHaveAttribute("aria-current", "page");
  });

  test("the tasks page fits a 320 px window", async ({ page }) => {
    const { projectId } = await seedTasks("Tasks Narrow");
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/tasks`);

    await expect(page.getByRole("heading", { name: "Tasks" })).toBeVisible();
    await expect(page.getByRole("table")).toBeVisible();
    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });
});
