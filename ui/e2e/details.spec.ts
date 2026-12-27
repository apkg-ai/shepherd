import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { post } from "./helpers/api";
import { agentSubmitsWork, createAgent, seedTask } from "./helpers/seed";

test.describe("detail page side column", () => {
  test("at 1440 px the task page puts eligibility beside the documents", async ({ page }) => {
    const { projectId, task } = await seedTask("Details Wide");
    await page.setViewportSize({ width: 1440, height: 900 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/tasks/${task.id}`);

    const eligibility = page.getByRole("region", { name: "Eligibility" });
    const documents = page.getByRole("heading", { name: "Documents" });
    await expect(eligibility).toBeVisible();
    await expect(documents).toBeVisible();

    const aside = await eligibility.boundingBox();
    const main = await documents.boundingBox();
    expect(aside!.x).toBeGreaterThan(main!.x + main!.width);

    await expect(eligibility).toHaveCSS("border-top-width", "0px");
  });

  test("at 390 px the task page stacks the aside first and fits the width", async ({ page }) => {
    const { projectId, task } = await seedTask("Details Narrow");
    await page.setViewportSize({ width: 390, height: 844 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/tasks/${task.id}`);

    const eligibility = page.getByRole("region", { name: "Eligibility" });
    const documents = page.getByRole("heading", { name: "Documents" });
    await expect(eligibility).toBeVisible();
    await expect(documents).toBeVisible();

    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(390);

    const aside = await eligibility.boundingBox();
    const main = await documents.boundingBox();
    expect(aside!.y).toBeLessThan(main!.y);
  });

  test("at 1440 px the submission page puts the decision beside the report", async ({ page }) => {
    const { projectId, task } = await seedTask("Details Decision", {
      planning_required: false,
      work_review: "human",
    });
    const agent = await createAgent("details producer");
    const submission = await agentSubmitsWork(projectId, task.id, agent.token);
    await page.setViewportSize({ width: 1440, height: 900 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/submissions/${submission.id}`);

    const decision = page.getByRole("region", { name: "Decision" });
    const report = page.getByRole("heading", { name: "Report" });
    await expect(decision).toBeVisible();
    await expect(report).toBeVisible();

    const aside = await decision.boundingBox();
    const main = await report.boundingBox();
    expect(aside!.x).toBeGreaterThan(main!.x + main!.width);
  });

  test("at 1440 px the side column stays in view while the page scrolls", async ({ page }) => {
    const { projectId, task } = await seedTask("Details Sticky");
    // Enough content to scroll far past the side column's initial position.
    for (let i = 0; i < 10; i++) {
      await post(`/api/v1/projects/${projectId}/documents`, {
        owner_kind: "task",
        owner_id: task.id,
        kind: "finding",
        title: `Sticky finding number ${i} for scrolling`,
        body: "Seeded to make the page long.",
        links: [],
      });
    }
    await page.setViewportSize({ width: 1440, height: 500 });
    await login(page);
    await page.goto(`/#/projects/${projectId}/tasks/${task.id}`);

    const nextStep = page.getByRole("heading", { name: "Next step" });
    await expect(nextStep).toBeVisible();
    // Wait for the seeded documents so the page has its full height.
    await expect(
      page.getByRole("link", { name: "Sticky finding number 9 for scrolling" }),
    ).toBeVisible();

    const initialTop = (await nextStep.boundingBox())!.y;
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    const scrolled = await page.evaluate(() => window.scrollY);
    expect(scrolled).toBeGreaterThan(initialTop);
    await expect(nextStep).toBeInViewport();
  });
});
