import type { Page } from "@playwright/test";
import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get } from "./helpers/api";
import { agentSubmitsWork, createAgent, seedTask } from "./helpers/seed";

async function reportPlan(page: Page, summary: string) {
  await page.getByRole("button", { name: "Report success" }).click();
  const dialog = page.getByRole("dialog", { name: "Report success" });
  await expect(dialog.getByText(/This report cites the selected plan/)).toBeVisible();
  await dialog.getByLabel("Summary").fill(summary);
  await dialog.getByRole("button", { name: "Submit report" }).click();
  await expect(dialog).toBeHidden();
}

async function decide(page: Page, action: "Approve" | "Request changes", reason: string) {
  await page.getByRole("button", { name: action }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox").fill(reason);
  await dialog.getByRole("button", { name: action }).click();
  await expect(dialog).toBeHidden();
}

const breadcrumb = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

test("reject, revise and resubmit shows every submission and decision", async ({ page }) => {
  const { projectId, task } = await seedTask("Review Flow", {
    planning_required: true,
    plan_review: "human",
    work_review: "human",
  });
  const taskTitle = "Review Flow task";

  await login(page);
  await page.goto(`/#/projects/${projectId}/tasks/${task.id}`);
  await page.getByRole("button", { name: "Claim planning" }).click();
  await expect(page.getByText(/You hold the planning claim until/)).toBeVisible();

  await page.getByRole("link", { name: "Write a plan" }).click();
  await page.getByLabel("Title", { exact: true }).fill("Parser plan");
  await page.getByLabel("Body", { exact: true }).fill("Step one\n\nShip it");
  await page.getByRole("button", { name: "Create document" }).click();
  await page.getByRole("button", { name: "Use revision 1 as the task plan" }).click();
  await expect(page.getByText("Selected plan")).toBeVisible();
  await breadcrumb(page).getByRole("link", { name: taskTitle, exact: true }).click();
  await reportPlan(page, "First plan");

  await breadcrumb(page).getByRole("link", { name: "Review Flow", exact: true }).click();
  await page
    .getByRole("navigation", { name: "Project" })
    .getByRole("link", { name: /^Review/ })
    .click();
  await page.getByRole("tab", { name: "Plans" }).click();
  await page
    .getByRole("tabpanel")
    .getByRole("link", { name: new RegExp(taskTitle) })
    .click();
  await expect(page.getByRole("heading", { name: "Plan submission" })).toBeVisible();
  await decide(page, "Request changes", "Add a test step");
  await expect(page.getByText(/Changes were requested on this submission/)).toBeVisible();

  await page.getByRole("main").getByRole("link", { name: taskTitle, exact: true }).click();
  await page.getByRole("button", { name: "Claim planning" }).click();
  await expect(page.getByText(/You hold the planning claim until/)).toBeVisible();
  await page.getByRole("link", { name: "Parser plan (latest: revision 1)" }).click();
  await page.getByRole("link", { name: "New revision" }).click();
  await page.getByLabel("Body", { exact: true }).fill("Step one\n\nTest it\n\nShip it");
  await page.getByRole("button", { name: "Save revision" }).click();
  await page.getByRole("button", { name: "Use revision 2 as the task plan" }).click();
  await expect(page.getByText("Selected plan")).toBeVisible();
  await breadcrumb(page).getByRole("link", { name: taskTitle, exact: true }).click();
  await reportPlan(page, "Second plan");

  const history = page.getByRole("region", { name: "Submissions and reviews" });
  await expect(history.getByRole("listitem")).toHaveCount(2);
  await history
    .getByRole("listitem")
    .first()
    .getByRole("link", { name: "Plan submission" })
    .click();
  const changes = page.getByRole("region", {
    name: "What changed since the last request for changes",
  });
  await expect(changes.getByText("Add a test step")).toBeVisible();
  await expect(changes.getByText("Revision 1 → revision 2")).toBeVisible();
  await expect(changes.locator("ins")).toContainText("Test it");
  await decide(page, "Approve", "Good now");
  await expect(page.getByText("This submission was accepted. It is read-only.")).toBeVisible();

  await page.getByRole("main").getByRole("link", { name: taskTitle, exact: true }).click();
  const items = history.getByRole("listitem");
  await expect(items).toHaveCount(2);
  await expect(items.nth(0)).toContainText("Accepted");
  await expect(items.nth(0)).toContainText("Good now");
  await expect(items.nth(1)).toContainText("Changes requested");
  await expect(items.nth(1)).toContainText("Add a test step");

  const after = await get(`/api/v1/projects/${projectId}/tasks/${task.id}`);
  expect(after.phase).toBe("execution");
  expect(after.accepted_plan_submission_ids).toHaveLength(1);
  const submissions = await get(`/api/v1/projects/${projectId}/submissions?task_id=${task.id}`);
  expect(submissions.items.map((s: { status: string }) => s.status)).toEqual([
    "accepted",
    "rejected",
  ]);
});

test("owner cannot decide an agent-policy submission", async ({ page }) => {
  const { projectId, task } = await seedTask("Agent Policy", {
    planning_required: false,
    work_review: "agent",
  });
  const agent = await createAgent("policy producer");
  const submission = await agentSubmitsWork(projectId, task.id, agent.token);
  expect(submission.policy).toBe("agent");

  await login(page);
  await page.goto(`/#/projects/${projectId}/review?tab=work`);
  await expect(page.getByText("No work awaiting review")).toBeVisible();
  await page
    .getByRole("group", { name: "Waiting for" })
    .getByRole("button", { name: /^Agents/ })
    .click();
  const row = page
    .getByRole("tabpanel")
    .getByRole("row")
    .filter({ has: page.getByRole("link", { name: /Agent Policy task/ }) });
  await expect(row.getByRole("cell", { name: "An agent", exact: true })).toBeVisible();
  await row.getByRole("link", { name: /Agent Policy task/ }).click();

  await expect(
    page.getByText(/needs an independent agent reviewer: an agent other than the producer/),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Approve" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Request changes" })).toHaveCount(0);

  await expect(
    api(
      "POST",
      `/api/v1/projects/${projectId}/submissions/${submission.id}/reviews`,
      { decision: "approve", reason: "" },
      { ifMatch: submission.revision },
    ),
  ).rejects.toThrow(/ 403 /);
  const after = await get(`/api/v1/projects/${projectId}/submissions/${submission.id}`);
  expect(after).toMatchObject({ status: "pending", revision: submission.revision });
});

test("review dialogs are keyboard operable and restore focus", async ({ page }) => {
  const { projectId, task } = await seedTask("Keyboard Review", {
    planning_required: false,
    work_review: "human",
  });
  const agent = await createAgent("keyboard producer");
  const submission = await agentSubmitsWork(projectId, task.id, agent.token);

  await login(page);
  await page.goto(`/#/projects/${projectId}/submissions/${submission.id}`);
  const requestChanges = page.getByRole("button", { name: "Request changes" });
  await requestChanges.focus();
  await page.keyboard.press("Enter");
  const rejectDialog = page.getByRole("dialog", { name: "Request changes" });
  await expect(rejectDialog).toBeVisible();
  await expect(rejectDialog).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(rejectDialog).toBeHidden();
  await expect(requestChanges).toBeFocused();

  await page.getByRole("button", { name: "Approve" }).focus();
  await page.keyboard.press("Enter");
  const approveDialog = page.getByRole("dialog", { name: "Approve this submission" });
  await approveDialog.getByLabel("Note (optional)").focus();
  await page.keyboard.type("Looks good");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(approveDialog.getByRole("button", { name: "Approve" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(approveDialog).toBeHidden();
  await expect(page.getByRole("heading", { name: "Work submission" })).toBeFocused();

  const reviews = await get(`/api/v1/projects/${projectId}/submissions/${submission.id}/reviews`);
  expect(reviews.items).toMatchObject([{ decision: "approve", reason: "Looks good" }]);
});
