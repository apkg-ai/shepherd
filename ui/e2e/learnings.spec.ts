import type { Page } from "@playwright/test";
import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { seedTask } from "./helpers/seed";

const breadcrumb = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

test("reported learnings show on the submission, the epic and the task sessions", async ({
  page,
}) => {
  const { projectId, epicId, task } = await seedTask(
    "Learnings Flow",
    { planning_required: false, work_review: "human" },
    { memory: true },
  );
  const taskTitle = "Learnings Flow task";
  const learnings = "Keep retries idempotent and verify signatures before trusting payloads.";

  await login(page);
  // Load the epic's learnings while empty, so the end checks a cached list refreshes.
  await page.goto(`/#/projects/${projectId}/epics/${epicId}`);
  const epicLearnings = page.getByRole("region", { name: "Epic learnings" });
  await expect(epicLearnings.getByText(/No accepted learnings yet/)).toBeVisible();
  await page.goto(`/#/projects/${projectId}/tasks/${task.id}`);

  // Claim execution and follow "Write a finding" out of the report dialog.
  await page.getByRole("button", { name: "Claim execution" }).click();
  await expect(page.getByText(/You hold the execution claim until/)).toBeVisible();
  await page.getByRole("button", { name: "Report success" }).click();
  const dialog = page.getByRole("dialog", { name: "Report success" });
  await dialog.getByRole("link", { name: "Write a finding" }).click();

  await page.getByLabel("Title", { exact: true }).fill("Learnings finding");
  await page.getByLabel("Body", { exact: true }).fill("What worked and what to avoid.");
  await page.getByRole("button", { name: "Create document" }).click();
  await breadcrumb(page).getByRole("link", { name: taskTitle, exact: true }).click();

  // Report success with the finding checked, a summary and learnings.
  await page.getByRole("button", { name: "Report success" }).click();
  const report = page.getByRole("dialog", { name: "Report success" });
  await report.getByRole("checkbox", { name: /Learnings finding · revision 1/ }).click();
  await report.getByLabel("Summary").fill("Implemented the flow.");
  await report.getByLabel("Learnings (optional)").fill(learnings);
  await report.getByRole("button", { name: "Submit report" }).click();
  await expect(report).toBeHidden();

  // The work submission shows the learnings and is approved from the review queue.
  await breadcrumb(page).getByRole("link", { name: "Learnings Flow", exact: true }).click();
  await page
    .getByRole("navigation", { name: "Project" })
    .getByRole("link", { name: /^Review/ })
    .click();
  await page.getByRole("tab", { name: "Work" }).click();
  await page
    .getByRole("tabpanel")
    .getByRole("link", { name: new RegExp(taskTitle) })
    .click();

  const reportRegion = page.getByRole("region", { name: "Report" });
  await expect(reportRegion.getByText("Learnings")).toBeVisible();
  await expect(reportRegion.getByText(learnings)).toBeVisible();

  await page.getByRole("button", { name: "Approve" }).click();
  const approve = page.getByRole("dialog", { name: "Approve this submission" });
  await approve.getByRole("textbox").fill("Good learnings");
  await approve.getByRole("button", { name: "Approve" }).click();
  await expect(approve).toBeHidden();
  await expect(page.getByText("This submission was accepted. It is read-only.")).toBeVisible();

  // In-app navigation keeps the cache: the epic's learnings must refresh without a reload.
  await page.getByRole("main").getByRole("link", { name: taskTitle, exact: true }).click();
  await breadcrumb(page).getByRole("link", { name: "Learnings Flow epic", exact: true }).click();
  await expect(epicLearnings.getByText(learnings)).toBeVisible();
  await expect(epicLearnings.getByRole("link", { name: taskTitle })).toHaveAttribute(
    "href",
    new RegExp(`/projects/${projectId}/tasks/${task.id}$`),
  );

  await page.goto(`/#/projects/${projectId}/tasks/${task.id}`);
  const sessions = page.getByRole("region", { name: "Sessions" });
  await expect(sessions.getByText("Learnings")).toBeVisible();
  await expect(sessions.getByText(learnings)).toBeVisible();
});
