import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { get, post } from "./helpers/api";
import { agentSubmitsWork, createAgent, seedMemory, seedTask } from "./helpers/seed";

const TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "best-practice"];
const DISABLED_RULES = ["frame-tested", "hidden-content"];

async function auditBothThemes(page: Page, name: string) {
  for (const theme of ["light", "dark"] as const) {
    await page.evaluate((t) => {
      localStorage.setItem("shepherd-theme", t);
      document.documentElement.dataset["theme"] = t;
    }, theme);
    await page.waitForTimeout(150);
    const results = await new AxeBuilder({ page })
      .withTags(TAGS)
      .disableRules(DISABLED_RULES)
      .analyze();
    expect(
      results.violations,
      `${name} [${theme}]: ${results.violations
        .map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)
        .join(" | ")}`,
    ).toEqual([]);
  }
  await page.evaluate(() => localStorage.removeItem("shepherd-theme"));
}

/** The live event stream keeps the network busy, so wait for the page's own heading instead. */
async function settled(page: Page) {
  await expect(page.getByRole("main").getByRole("heading").first()).toBeVisible();
  await expect(page.getByText("Loading…")).toHaveCount(0);
}

async function auditRoute(page: Page, path: string, name: string) {
  await page.goto(path);
  await settled(page);
  await auditBothThemes(page, name);
}

test("login screen passes WCAG AA in both themes", async ({ page }) => {
  await auditRoute(page, "/#/login", "login");
});

test("project list passes WCAG AA in both themes", async ({ page }) => {
  await login(page);
  await auditRoute(page, "/#/", "project-list");
});

test("not-found screen passes WCAG AA in both themes", async ({ page }) => {
  await page.goto("/#/definitely-not-a-route");
  await expect(page.getByText("Page not found")).toBeVisible();
  await auditBothThemes(page, "not-found");
});

/**
 * Hierarchy screen a11y audits.
 * Seeds data via the API, then audits each route in both themes.
 * Runs after the hierarchy.spec flow (tests share the server).
 */
test.describe("hierarchy a11y", () => {
  let projectId: string;
  let goalId: string;
  let epicId: string;
  let taskId: string;

  test.beforeAll(async () => {
    const project = await post("/api/v1/projects", { name: "A11y Test" });
    projectId = project.id;

    const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: "A11y Goal" });
    goalId = goal.id;

    const epic = await post(`/api/v1/projects/${projectId}/epics`, {
      goal_id: goalId,
      title: "A11y Epic",
    });
    epicId = epic.id;

    const task = await post(`/api/v1/projects/${projectId}/tasks`, {
      epic_id: epicId,
      title: "A11y Task",
      type_key: "code",
    });
    taskId = task.id;
  });

  test("project overview passes WCAG AA", async ({ page }) => {
    await login(page);
    await page.goto(`/#/projects/${projectId}`);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    // The tree is the default view; the graph stays excluded — React Flow nodes nest
    // interactive elements by design
    await expect(page.getByText("A11y Goal")).toBeVisible();
    await auditBothThemes(page, "project-overview-tree");
    await page
      .getByRole("group", { name: "View", exact: true })
      .getByRole("button", { name: "Cards", exact: true })
      .click();
    await expect(page.getByRole("group", { name: "Filter by status" })).toBeVisible();
    await auditBothThemes(page, "project-overview-cards");
  });

  test("goal detail passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/goals/${goalId}`, "goal-detail");
  });

  test("epic detail passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/epics/${epicId}`, "epic-detail");
  });

  test("project tasks pass WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/tasks`, "project-tasks");
  });

  test("task detail passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/tasks/${taskId}`, "task-detail");
  });

  test("goal form passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/goals/new`, "goal-form");
  });

  test("epic form passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/goals/${goalId}/epics/new`, "epic-form");
  });

  test("task form passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/epics/${epicId}/tasks/new`, "task-form");
  });
});

/**
 * Graph a11y audit.
 * Seeds a project with epics and dependencies, then audits the goal detail
 * (which hosts the dependency graph) in both themes.
 */
test.describe("graph a11y", () => {
  let graphProjectId: string;
  let graphGoalId: string;

  test.beforeAll(async () => {
    const project = await post("/api/v1/projects", { name: "A11y Graph" });
    graphProjectId = project.id;

    const goal = await post(`/api/v1/projects/${graphProjectId}/goals`, {
      title: "A11y Graph Goal",
    });
    graphGoalId = goal.id;

    const epicA = await post(`/api/v1/projects/${graphProjectId}/epics`, {
      goal_id: graphGoalId,
      title: "A11y Epic A",
    });
    const epicB = await post(`/api/v1/projects/${graphProjectId}/epics`, {
      goal_id: graphGoalId,
      title: "A11y Epic B",
    });

    await post(`/api/v1/projects/${graphProjectId}/dependencies`, {
      level: "epic",
      dependent_id: epicB.id,
      prerequisite_id: epicA.id,
    });
  });

  test("goal detail with graph passes WCAG AA", async ({ page }) => {
    await login(page);
    // React Flow's internal canvas uses aria-label but may produce presentational
    // elements that axe flags; exclude the .react-flow internals from the audit
    // while still scanning the toolbar and surrounding UI.
    await page.goto(`/#/projects/${graphProjectId}/goals/${graphGoalId}`);
    await settled(page);
    await expect(page.locator(".react-flow__node").first()).toBeVisible();
    for (const theme of ["light", "dark"] as const) {
      await page.evaluate((t) => {
        localStorage.setItem("shepherd-theme", t);
        document.documentElement.dataset["theme"] = t;
      }, theme);
      await page.waitForTimeout(150);
      const results = await new AxeBuilder({ page })
        .withTags(TAGS)
        .disableRules(DISABLED_RULES)
        // React Flow renders SVG edges with presentation-only elements that
        // may trip generic a11y rules; the canvas itself carries an aria-label.
        .exclude(".react-flow__edges")
        .analyze();
      expect(
        results.violations,
        `goal-detail-graph [${theme}]: ${results.violations
          .map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)
          .join(" | ")}`,
      ).toEqual([]);
    }
    await page.evaluate(() => localStorage.removeItem("shepherd-theme"));
  });

  test("graph cards view passes WCAG AA", async ({ page }) => {
    await login(page);
    await page.goto(`/#/projects/${graphProjectId}/goals/${graphGoalId}`);
    await page
      .getByRole("group", { name: "View", exact: true })
      .getByRole("button", { name: "Cards", exact: true })
      .click();
    await expect(page.getByRole("group", { name: "Filter by status" })).toBeVisible();
    await auditBothThemes(page, "graph-cards-view");
  });
});

/** Documents and review screens, seeded with a pending agent-produced work submission. */
test.describe("documents and review a11y", () => {
  let projectId: string;
  let taskId: string;
  let noteId: string;
  let submissionId: string;

  test.beforeAll(async () => {
    const seeded = await seedTask("A11y Review", {
      planning_required: false,
      work_review: "human",
    });
    projectId = seeded.projectId;
    taskId = seeded.task.id;
    const note = await post(`/api/v1/projects/${projectId}/documents`, {
      owner_kind: "project",
      owner_id: projectId,
      kind: "note",
      title: "A11y note",
      body: "# Heading\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n- [x] done\n\n[link](https://example.com)",
      links: ["https://example.com/ref"],
    });
    noteId = note.id;
    const agent = await createAgent("a11y producer");
    submissionId = (await agentSubmitsWork(projectId, taskId, agent.token)).id;
    // The knowledge audit covers the existing-memory state with its diff.
    await seedMemory(projectId);
  });

  test("knowledge passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/knowledge`, "knowledge");
  });

  test("document detail passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/documents/${noteId}`, "document-detail");
  });

  test("document editor passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/documents/${noteId}/edit`, "document-editor");
  });

  test("review queue passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/review?tab=work`, "review-queue");
  });

  test("submission detail passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/submissions/${submissionId}`, "submission");
  });

  test("task detail with documents and history passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/tasks/${taskId}`, "task-detail-review");
  });
});

/** Step 020 views: agents, settings, history, the issued-token dialog and the sign-in dialog. */
test.describe("settings, identity and history a11y", () => {
  let projectId: string;

  test.beforeAll(async () => {
    const seeded = await seedTask("A11y Settings", { planning_required: false });
    projectId = seeded.projectId;
    await createAgent("a11y listed agent");
  });

  test("agents screen passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, "/#/settings/agents", "agents");
  });

  test("issued token dialog passes WCAG AA", async ({ page }) => {
    await login(page);
    await page.goto("/#/settings/agents");
    await settled(page);
    await page.getByRole("button", { name: "New agent" }).first().click();
    const form = page.getByRole("dialog", { name: "New agent" });
    await form.getByLabel("Name").fill("a11y token agent");
    await form.getByRole("button", { name: "Issue token" }).click();
    await expect(page.getByRole("dialog", { name: "Copy the agent's token" })).toBeVisible();
    await auditBothThemes(page, "agent-token");
  });

  test("project settings pass WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/settings`, "project-settings");
  });

  test("project history passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/history`, "history");
    expect((await get(`/api/v1/projects/${projectId}/history`)).items.length).toBeGreaterThan(0);
  });

  test("project history with a filter applied passes WCAG AA", async ({ page }) => {
    await login(page);
    await auditRoute(page, `/#/projects/${projectId}/history?kind=work`, "history-filtered");
  });

  test("import dialog passes WCAG AA", async ({ page }) => {
    await login(page);
    await page.goto("/#/");
    await settled(page);
    await page.getByRole("button", { name: "Import project" }).first().click();
    await expect(page.getByRole("dialog", { name: "Import a project" })).toBeVisible();
    await auditBothThemes(page, "import-dialog");
  });

  test("sign-in dialog passes WCAG AA", async ({ page, context }) => {
    await login(page);
    await page.goto("/#/");
    await settled(page);
    await context.clearCookies();
    await page
      .getByRole("group", { name: "Show" })
      .getByRole("button", { name: "Active and archived" })
      .click();
    await expect(page.getByRole("dialog", { name: "Sign in to continue" })).toBeVisible();
    await auditBothThemes(page, "sign-in-dialog");
  });
});
