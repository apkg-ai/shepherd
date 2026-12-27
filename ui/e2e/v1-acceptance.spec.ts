import { readFileSync } from "node:fs";
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get, post } from "./helpers/api";
import { agentSubmitsWork, createAgent, pendingSubmission } from "./helpers/seed";

const reference = JSON.parse(
  readFileSync(new URL("../../plan/examples/reference-project.json", import.meta.url), "utf8"),
);

/** The reference Space Game imported as a fresh copy; looks ids up by title. */
async function importSpaceGame() {
  const imported = await post("/api/v1/imports", reference);
  const ids = new Map<string, string>(
    imported.id_map.map((entry: { old_id: string; new_id: string }) => [
      entry.old_id,
      entry.new_id,
    ]),
  );
  const byTitle = (items: { id: string; title: string }[], title: string) =>
    ids.get(items.find((item) => item.title === title)!.id)!;
  return {
    projectId: imported.project_id as string,
    goal: (title: string) => byTitle(reference.goals, title),
    epic: (title: string) => byTitle(reference.epics, title),
    task: (title: string) => byTitle(reference.tasks, title),
  };
}

const task = (projectId: string, taskId: string) =>
  get(`/api/v1/projects/${projectId}/tasks/${taskId}`);

/** The planner prepares and reports a plan; the task moves to plan review. */
async function planEarly(projectId: string, taskId: string, token: string) {
  const grant = await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${taskId}/claims`,
    { phase: "plan" },
    { token, ifMatch: (await task(projectId, taskId)).revision },
  );
  const plan = await api(
    "POST",
    `/api/v1/projects/${projectId}/documents`,
    {
      owner_kind: "task",
      owner_id: taskId,
      kind: "plan",
      title: "Targeting plan",
      body: "Assumes the combat foundation's hit model.",
      links: [],
    },
    { token },
  );
  await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${taskId}/plan`,
    { document_revision_id: plan.latest_revision_id },
    { token, ifMatch: (await task(projectId, taskId)).revision },
  );
  await api(
    "POST",
    `/api/v1/projects/${projectId}/claims/${grant.claim.id}/report`,
    {
      outcome: "succeeded",
      summary: "Plan ready.",
      document_revision_ids: [plan.latest_revision_id],
      links: [],
    },
    { token, headers: { "X-Lease-Token": grant.lease_token } },
  );
}

/** Another agent claims the pending plan review and approves it. */
async function approvePlan(projectId: string, taskId: string, token: string) {
  const submission = await pendingSubmission(projectId, taskId);
  const grant = await api(
    "POST",
    `/api/v1/projects/${projectId}/tasks/${taskId}/claims`,
    { phase: "review", submission_id: submission.id },
    { token, ifMatch: (await task(projectId, taskId)).revision },
  );
  await api(
    "POST",
    `/api/v1/projects/${projectId}/submissions/${submission.id}/reviews`,
    { decision: "approve", reason: "Independent check passed.", claim_id: grant.claim.id },
    { token, ifMatch: submission.revision, headers: { "X-Lease-Token": grant.lease_token } },
  );
}

/** Moves focus forward with Tab alone until `target` has it. */
async function tabTo(page: Page, target: Locator) {
  for (let presses = 0; presses < 100; presses++) {
    if (await target.evaluate((el) => el === document.activeElement)) return;
    await page.keyboard.press("Tab");
  }
  throw new Error("Tab never reached the target");
}

/** The owner approves pending work by keyboard alone. */
async function approveByKeyboard(page: Page, projectId: string, taskId: string) {
  const submission = await pendingSubmission(projectId, taskId);
  await page.goto(`/#/projects/${projectId}/submissions/${submission.id}`);
  await expect(page.getByRole("heading", { name: "Work submission" })).toBeVisible();
  await tabTo(page, page.getByRole("button", { name: "Approve" }));
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Approve this submission" });
  await tabTo(page, dialog.getByLabel("Note (optional)"));
  await page.keyboard.type("Verified in the build");
  await tabTo(page, dialog.getByRole("button", { name: "Approve" }));
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  await expect(page.getByText("This submission was accepted. It is read-only.")).toBeVisible();
}

async function fitsWidth(page: Page) {
  const widths = await page.evaluate(() => ({
    scroll: document.documentElement.scrollWidth,
    client: document.documentElement.clientWidth,
  }));
  expect(widths.scroll).toBeLessThanOrEqual(widths.client);
}

const eligibility = (page: Page) => page.getByRole("region", { name: "Eligibility" });

for (const width of [1280, 320]) {
  test(`Space Game: plan early, unlock, review and watch it update live at ${width}px`, async ({
    context,
  }) => {
    const game = await importSpaceGame();
    const p = game.projectId;
    const [planner, reviewer, executor] = await Promise.all([
      createAgent(`planner ${width}`),
      createAgent(`plan reviewer ${width}`),
      createAgent(`executor ${width}`),
    ]);
    const targeting = game.task("Implement targeting");
    const errors: string[] = [];
    const open = async (path: string) => {
      const page = await context.newPage();
      await page.setViewportSize({ width, height: 800 });
      page.on("pageerror", (error) => errors.push(error.message));
      page.on("console", (message) => {
        if (message.type() === "error") errors.push(message.text());
      });
      await page.goto(path);
      return page;
    };

    const signIn = await context.newPage();
    await login(signIn);
    await signIn.close();
    const goal = await open(`/#/projects/${p}/goals/${game.goal("Playable combat prototype")}`);
    const header = goal.getByRole("main").locator("header");
    await expect(header).toContainText("0 of 4");
    const downstream = await open(`/#/projects/${p}/tasks/${targeting}`);
    await expect(downstream.getByText("Planning", { exact: true })).toBeVisible();
    await expect(eligibility(downstream)).toContainText("Planning can be claimed now.");
    await expect(eligibility(downstream)).not.toContainText("Execution can be claimed now.");

    // A plan is prepared and independently approved while its epic still waits.
    await planEarly(p, targeting, planner.token);
    await expect(downstream.getByText("Plan review", { exact: true })).toBeVisible();
    await approvePlan(p, targeting, reviewer.token);
    await expect(downstream.getByText("Execution", { exact: true })).toBeVisible();
    await expect(eligibility(downstream)).toContainText("Nothing can be claimed right now.");
    await expect(eligibility(downstream).getByRole("list")).toBeVisible();

    // The upstream epic finishes; its human-reviewed task is approved by keyboard.
    await agentSubmitsWork(p, game.task("Research combat rules"), executor.token);
    await agentSubmitsWork(p, game.task("Code combat foundation"), executor.token);
    const review = await open("/#/");
    await approveByKeyboard(review, p, game.task("Code combat foundation"));

    await expect(header).toContainText("1 of 4");
    await expect(eligibility(downstream)).toContainText("Execution can be claimed now.");
    await expect(eligibility(downstream).getByRole("list", { name: "Blocked" })).toHaveCount(0);

    // The unlocked task runs on the approved plan and its result is reviewed.
    await agentSubmitsWork(p, targeting, executor.token);
    await expect(downstream.getByText("Work review", { exact: true })).toBeVisible();
    await approveByKeyboard(review, p, targeting);
    await expect(
      downstream.getByRole("main").locator("header").getByText("Done", { exact: true }),
    ).toBeVisible();
    await expect(header).toContainText("2 of 4");

    const done = await task(p, targeting);
    expect(done).toMatchObject({ status: "done", phase: "complete", attempt_count: 1 });
    const sessions = await get(`/api/v1/projects/${p}/tasks/${targeting}/sessions`);
    const producers = sessions.items.map((s: { actor_id: string; phase: string }) =>
      [s.phase, s.actor_id].join(" "),
    );
    expect(producers.sort()).toEqual([`execute ${executor.id}`, `plan ${planner.id}`]);
    for (const page of [goal, downstream, review]) await fitsWidth(page);
    expect(errors).toEqual([]);
  });
}
