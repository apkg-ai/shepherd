import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get, post } from "./helpers/api";

test.describe("dependency graph", () => {
  let projectId: string;
  let goalId: string;
  let epicIds: string[];

  test.beforeAll(async () => {
    const project = await post("/api/v1/projects", { name: "Graph Test" });
    projectId = project.id;

    const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: "Graph Goal" });
    goalId = goal.id;

    const epicA = await post(`/api/v1/projects/${projectId}/epics`, {
      goal_id: goalId,
      title: "Epic Alpha",
    });
    const epicB = await post(`/api/v1/projects/${projectId}/epics`, {
      goal_id: goalId,
      title: "Epic Beta",
    });
    const epicC = await post(`/api/v1/projects/${projectId}/epics`, {
      goal_id: goalId,
      title: "Epic Gamma",
    });
    epicIds = [epicA.id, epicB.id, epicC.id];

    // Alpha -> Beta and Alpha -> Gamma
    await post(`/api/v1/projects/${projectId}/dependencies`, {
      level: "epic",
      dependent_id: epicB.id,
      prerequisite_id: epicA.id,
    });
    await post(`/api/v1/projects/${projectId}/dependencies`, {
      level: "epic",
      dependent_id: epicC.id,
      prerequisite_id: epicA.id,
    });
  });

  test("a failed goal expansion stays open and explains itself", async ({ page }) => {
    await login(page);
    await page.route(`**/api/v1/projects/${projectId}/goals/${goalId}/graph`, (route) =>
      route.fulfill({
        status: 422,
        contentType: "application/problem+json",
        body: JSON.stringify({
          type: "urn:shepherd:error:graph_too_large",
          title: "Graph too large",
          status: 422,
          code: "graph_too_large",
          detail: "scripted",
          request_id: crypto.randomUUID(),
        }),
      }),
    );
    await page.goto(`/#/projects/${projectId}?view=graph`);
    await page.getByRole("button", { name: "Show epics" }).click();

    const alert = page.getByRole("alert");
    await expect(alert).toContainText("Graph too large");
    await expect(alert.getByRole("button", { name: "Retry" })).toBeVisible();
    await expect(page.getByRole("link", { name: "Open this goal's epic list" })).toHaveAttribute(
      "href",
      new RegExp(`/goals/${goalId}$`),
    );
    await expect(page.getByRole("button", { name: "Hide epics" })).toBeVisible();
  });

  test("goal detail shows graph toolbar", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    const toolbar = page.getByRole("group", { name: "Graph controls" });
    await expect(toolbar).toBeVisible();
    const viewSwitch = page.getByRole("group", { name: "View", exact: true });
    await expect(viewSwitch.getByRole("button", { name: "Graph", exact: true })).toBeVisible();
    await expect(viewSwitch.getByRole("button", { name: "Cards", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Fit to view" })).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });

  test("toggle between graph and cards views", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    // Wait for graph to load — toolbar and Fit button indicate graph mode is active
    await expect(page.getByRole("button", { name: "Fit to view" })).toBeVisible();

    // Switch to the cards view
    const viewSwitch = page.getByRole("group", { name: "View", exact: true });
    await viewSwitch.getByRole("button", { name: "Cards", exact: true }).click();
    await expect(page.getByText("Epic Alpha")).toBeVisible();
    await expect(page.getByText("Epic Beta")).toBeVisible();
    await expect(page.getByText("Epic Gamma")).toBeVisible();

    // Switch back to the graph view
    await viewSwitch.getByRole("button", { name: "Graph", exact: true }).click();
    await expect(page.getByRole("button", { name: "Fit to view" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Zoom in" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Zoom out" })).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });

  test("cards view shows epic cards with status filter", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);
    await page
      .getByRole("group", { name: "View", exact: true })
      .getByRole("button", { name: "Cards", exact: true })
      .click();

    const filterGroup = page.getByRole("group", { name: "Filter by status" });
    await expect(filterGroup).toBeVisible();
    await expect(page.getByRole("button", { name: "Active" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Done" })).toBeVisible();
    await expect(page.getByRole("button", { name: "All" })).toBeVisible();

    // Active filter is pressed by default
    await expect(page.getByRole("button", { name: "Active" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // All three epics visible under Active (all are open/active by default)
    await expect(page.getByText("Epic Alpha")).toBeVisible();
    await expect(page.getByText("Epic Beta")).toBeVisible();
    await expect(page.getByText("Epic Gamma")).toBeVisible();

    // All filter shows everything
    await page.getByRole("button", { name: "All" }).click();
    await expect(page.getByText("Epic Alpha")).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });

  test("clicking node opens side panel and navigates to detail", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    // Click a graph node to open the side panel
    const node = page.locator(`.react-flow__node[data-id="${epicIds[0]}"]`);
    await expect(node).toBeVisible();
    await node.click();

    // Side panel shows node details
    const panel = page.getByRole("complementary", { name: "Selected item details" });
    await expect(panel).toBeVisible();
    await expect(panel.getByText("Epic Alpha")).toBeVisible();

    // Navigate via "Open details" link
    await panel.getByRole("link", { name: "Open details" }).click();
    await expect(page).toHaveURL(new RegExp(`#/projects/${projectId}/epics/${epicIds[0]}$`));
    await expect(page.getByRole("heading", { name: "Epic Alpha" })).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });

  test("keyboard node selection opens the side panel", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    // Focus the node and select with Enter — React Flow fires the selection
    // change (not onNodeClick) for keyboard selection.
    const node = page.locator(`.react-flow__node[data-id="${epicIds[0]}"]`);
    await expect(node).toBeVisible();
    await node.focus();
    await page.keyboard.press("Enter");

    const panel = page.getByRole("complementary", { name: "Selected item details" });
    await expect(panel).toBeVisible();
    await expect(panel.getByText("Epic Alpha")).toBeVisible();
    await expect(page.getByRole("button", { name: "Add dependency" })).toBeEnabled();

    expect(consoleErrors).toEqual([]);
  });

  test("double-click and Enter drill into a node, and the breadcrumb returns", async ({ page }) => {
    const graph = `#/projects/${projectId}/goals/${goalId}`;
    const crumbs = page.getByRole("navigation", { name: "Breadcrumb" });
    await login(page);
    await page.goto(`/${graph}`);

    await page.locator(`.react-flow__node[data-id="${epicIds[1]}"]`).dblclick();
    await expect(page).toHaveURL(new RegExp(`#/projects/${projectId}/epics/${epicIds[1]}$`));
    await expect(page.getByRole("heading", { name: "Epic Beta" })).toBeVisible();
    await crumbs.getByRole("link", { name: "Graph Goal" }).click();
    await expect(page).toHaveURL(new RegExp(`${graph}$`));

    await page.locator(`.react-flow__node[data-id="${epicIds[2]}"]`).focus();
    await page.keyboard.press("Enter");
    const panel = page.getByRole("complementary", { name: "Selected item details" });
    await panel.getByRole("link", { name: "Open details" }).focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { name: "Epic Gamma" })).toBeVisible();
    await crumbs.getByRole("link", { name: "Graph Goal" }).focus();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(new RegExp(`${graph}$`));
    await expect(page.locator(`.react-flow__node[data-id="${epicIds[2]}"]`)).toBeVisible();
  });

  test("a refused cycle keeps the selection and adds no edge", async ({ page }) => {
    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);
    const panel = page.getByRole("complementary", { name: "Selected item details" });
    const edges = page.locator(".react-flow__edge");

    await page.locator(`.react-flow__node[data-id="${epicIds[0]}"]`).click();
    await expect(panel.getByText("Epic Alpha")).toBeVisible();
    const before = await edges.count();
    await page.getByRole("button", { name: "Add dependency" }).click();
    const dialog = page.getByRole("dialog", { name: "Add dependency" });
    // Beta already requires Alpha, so Alpha requiring Beta closes a cycle.
    await dialog.getByLabel("This item requires:").selectOption({ label: "Epic Beta" });
    await dialog.getByRole("button", { name: "Add" }).click();

    await expect(page.getByRole("alert")).toBeVisible();
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Close" }).click();
    await expect(panel.getByText("Epic Alpha")).toBeVisible();
    await expect(page.getByRole("button", { name: "Add dependency" })).toBeEnabled();
    await expect(edges).toHaveCount(before);
  });

  test("a dependency refused for active work keeps the selection and adds no edge", async ({
    page,
  }) => {
    const goal = await post(`/api/v1/projects/${projectId}/goals`, { title: "Busy Goal" });
    const busy = await post(`/api/v1/projects/${projectId}/epics`, {
      goal_id: goal.id,
      title: "Epic Busy",
    });
    await post(`/api/v1/projects/${projectId}/epics`, { goal_id: goal.id, title: "Epic Free" });
    const task = await post(`/api/v1/projects/${projectId}/tasks`, {
      epic_id: busy.id,
      title: "Claimed work",
      type_key: "code",
    });
    await api(
      "POST",
      `/api/v1/projects/${projectId}/tasks/${task.id}/claims`,
      { phase: "execute" },
      { ifMatch: task.revision },
    );

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goal.id}`);
    const panel = page.getByRole("complementary", { name: "Selected item details" });
    const edges = page.locator(".react-flow__edge");
    await page.locator(`.react-flow__node[data-id="${busy.id}"]`).click();
    await expect(panel.getByText("Epic Busy")).toBeVisible();
    const before = await edges.count();
    await page.getByRole("button", { name: "Add dependency" }).click();
    const dialog = page.getByRole("dialog", { name: "Add dependency" });
    await dialog.getByLabel("This item requires:").selectOption({ label: "Epic Free" });
    await dialog.getByRole("button", { name: "Add" }).click();

    await expect(page.getByRole("alert")).toBeVisible();
    await dialog.getByRole("button", { name: "Close" }).click();
    await expect(panel.getByText("Epic Busy")).toBeVisible();
    await expect(edges).toHaveCount(before);
    const graph = await get(`/api/v1/projects/${projectId}/goals/${goal.id}/graph`);
    expect(graph.dependencies).toEqual([]);
  });

  test("keyboard navigation: Enter on the Cards option works", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    // Focus the Cards option and activate with Enter
    const cardsButton = page
      .getByRole("group", { name: "View", exact: true })
      .getByRole("button", { name: "Cards", exact: true });
    await cardsButton.focus();
    await page.keyboard.press("Enter");

    await expect(page.getByRole("group", { name: "Filter by status" })).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });

  test("no console errors during graph interaction", async ({ page }) => {
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("Content Security Policy"))
        consoleErrors.push(msg.text());
    });

    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    // Interact with toolbar controls
    await expect(page.getByRole("group", { name: "Graph controls" })).toBeVisible();
    await page.getByRole("button", { name: "Fit to view" }).click();
    await page.getByRole("button", { name: "Zoom in" }).click();
    await page.getByRole("button", { name: "Zoom out" }).click();

    // Toggle views back and forth
    const viewSwitch = page.getByRole("group", { name: "View", exact: true });
    await viewSwitch.getByRole("button", { name: "Cards", exact: true }).click();
    await expect(page.getByText("Epic Alpha")).toBeVisible();
    await viewSwitch.getByRole("button", { name: "Graph", exact: true }).click();
    await expect(page.getByRole("button", { name: "Fit to view" })).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });
});
