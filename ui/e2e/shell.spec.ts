import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { post } from "./helpers/api";
import { agentSubmitsWork, createAgent, seedMemory, seedTask } from "./helpers/seed";

test.describe("app shell", () => {
  test("home renders the project list after login", async ({ page }) => {
    await login(page);
    await page.goto("/#/");

    await expect(page.getByRole("heading", { level: 1, name: "Shepherd" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Projects" })).toBeVisible();
  });

  test("skip link focuses the main region without changing the route", async ({ page }) => {
    await login(page);
    await page.goto("/#/");

    await page.keyboard.press("Tab");
    const skipLink = page.getByRole("link", { name: "Skip to content" });
    await expect(skipLink).toBeFocused();
    await page.keyboard.press("Enter");

    await expect(page.locator("main")).toBeFocused();
    await expect(page.getByRole("heading", { level: 1, name: "Shepherd" })).toBeVisible();
    await expect(page).toHaveURL(/#\/$/);
  });

  test("the shell fits 320 CSS px without horizontal scrolling", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 640 });
    await login(page);
    await page.goto("/#/");

    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await expect(page.getByRole("group", { name: "Theme" })).toBeInViewport({ ratio: 1 });
    const widths = await page.evaluate(() => ({
      scroll: document.documentElement.scrollWidth,
      client: document.documentElement.clientWidth,
    }));
    expect(widths.scroll).toBeLessThanOrEqual(widths.client);
  });

  test("unauthenticated visit redirects to login", async ({ page }) => {
    await page.goto("/#/");
    await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible();
    await expect(page).toHaveURL(/#\/login$/);
  });

  test("unknown routes show NotFound with a way back home", async ({ page }) => {
    await page.goto("/#/definitely-not-a-route");
    await expect(page.getByText("Page not found")).toBeVisible();
    await page.getByRole("link", { name: "Back home" }).click();
    await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible();
    await expect(page).toHaveURL(/#\/login$/);
  });
});

test.describe("project shell", () => {
  test("a project overview fits a 320 px window", async ({ page }) => {
    const { projectId } = await seedTask("Shell Narrow");
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}?view=graph`);

    await expect(page.getByRole("heading", { name: "Shell Narrow" })).toBeVisible();
    await expect(page.getByTestId("graph-canvas")).toBeVisible();
    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });

  test("knowledge and the review queue fit a 320 px window", async ({ page }) => {
    const { projectId, task } = await seedTask("Shell Narrow Pages", {
      planning_required: false,
      work_review: "human",
    });
    const agent = await createAgent("shell narrow producer");
    await agentSubmitsWork(projectId, task.id, agent.token);
    // The 320 px check covers the existing-memory state with its diff.
    await seedMemory(projectId);
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);

    await page.goto(`/#/projects/${projectId}/knowledge`);
    await expect(page.getByRole("heading", { name: "Knowledge" })).toBeVisible();
    // The heading renders before the memory queries finish; wait for the diff.
    await expect(page.getByText("Revision 1 → revision 2")).toBeVisible();
    let scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);

    await page.goto(`/#/projects/${projectId}/review?tab=work`);
    await expect(page.getByRole("heading", { name: "Review" })).toBeVisible();
    await expect(
      page.getByRole("tabpanel").getByRole("link", { name: /Shell Narrow Pages task/ }),
    ).toBeVisible();
    scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });

  test("a long unbroken goal title wraps in the overview list at 320 px", async ({ page }) => {
    const { projectId } = await seedTask("Shell Long Title");
    await post(`/api/v1/projects/${projectId}/goals`, { title: "W".repeat(30) });
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    await page
      .getByRole("group", { name: "View", exact: true })
      .getByRole("button", { name: "Cards", exact: true })
      .click();
    await expect(page.getByRole("link", { name: "W".repeat(30) })).toBeVisible();
    const scrollWidth = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(scrollWidth).toBeLessThanOrEqual(320);
  });

  test("a long unbroken project name wraps instead of running under the header actions", async ({
    page,
  }) => {
    const name = "W".repeat(30);
    const { projectId } = await seedTask(name);
    await page.setViewportSize({ width: 768, height: 700 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    const title = page.getByRole("heading", { name, level: 2 });
    await expect(title).toBeVisible();
    const fits = await title.evaluate((node) => node.scrollWidth <= node.clientWidth);
    expect(fits).toBe(true);
  });

  test("the main column fills a 1440 px window", async ({ page }) => {
    const { projectId } = await seedTask("Shell Wide");
    await page.setViewportSize({ width: 1440, height: 900 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);

    await expect(page.getByRole("heading", { name: "Shell Wide" })).toBeVisible();
    const contentWidth = await page.evaluate(() => {
      const main = document.querySelector("main")!;
      const style = getComputedStyle(main);
      return main.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    });
    expect(contentWidth).toBeGreaterThan(1200);
  });

  test("the project navigation folds into a menu button below 1024 px", async ({ page }) => {
    const { projectId } = await seedTask("Shell Menu");
    await page.setViewportSize({ width: 320, height: 800 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);
    await expect(page.getByRole("heading", { name: "Shell Menu" })).toBeVisible();

    const button = page.getByRole("button", { name: "Project menu" });
    const list = page.locator(`[id="${await button.getAttribute("aria-controls")}"]`);
    await expect(button).toBeVisible();
    await expect(button).toHaveAttribute("aria-expanded", "false");
    await expect(list).toBeHidden();

    await button.click();
    await expect(button).toHaveAttribute("aria-expanded", "true");
    await expect(list).toBeVisible();
    await expect(list.getByRole("link", { name: "Overview" })).toBeVisible();
    await expect(list.getByRole("link", { name: "Tasks" })).toBeVisible();

    await list.getByRole("link", { name: "History" }).click();
    await expect(page).toHaveURL(new RegExp(`/projects/${projectId}/history$`));
    await expect(button).toHaveAttribute("aria-expanded", "false");
    await expect(list).toBeHidden();
    await expect(button).toBeFocused();
  });

  test("the project navigation is a visible sidebar at 1440 px", async ({ page }) => {
    const { projectId } = await seedTask("Shell Sidebar");
    await page.setViewportSize({ width: 1440, height: 900 });
    await login(page);
    await page.goto(`/#/projects/${projectId}`);
    await expect(page.getByRole("heading", { name: "Shell Sidebar" })).toBeVisible();

    await expect(page.getByRole("button", { name: "Project menu" })).toBeHidden();
    const nav = page.getByRole("navigation", { name: "Project" });
    await expect(nav.getByRole("link", { name: "Overview" })).toBeVisible();
    await expect(nav.getByRole("link", { name: "Tasks" })).toBeVisible();
    await expect(nav.getByRole("link", { name: "History" })).toBeVisible();
  });
});

test.describe("dark theme", () => {
  test("the stored theme applies before React mounts, with no CSP violation", async ({ page }) => {
    const violations: string[] = [];
    page.on("console", (message) => {
      if (message.text().includes("Content Security Policy")) violations.push(message.text());
    });
    await page.addInitScript(() => {
      localStorage.setItem("shepherd-theme", "dark");
      const record = window as unknown as { firstTheme?: { theme?: string; mounted: boolean } };
      // Observes `document`, not `<html>`: init scripts run before the root element exists.
      new MutationObserver((_, observer) => {
        record.firstTheme = {
          theme: document.documentElement.dataset.theme,
          mounted: (document.getElementById("root")?.childElementCount ?? 0) > 0,
        };
        observer.disconnect();
      }).observe(document, { subtree: true, attributeFilter: ["data-theme"] });
    });
    await page.goto("/#/login");
    await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible();
    const first = await page.evaluate(
      () => (window as unknown as { firstTheme?: unknown }).firstTheme,
    );
    expect(first).toEqual({ theme: "dark", mounted: false });
    expect(violations).toEqual([]);
  });

  test("manual toggle applies and survives reload", async ({ page }) => {
    await login(page);
    await page.goto("/#/");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");

    await page.getByRole("button", { name: "Dark" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect(page.getByRole("button", { name: "Dark" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");

    await page.getByRole("button", { name: "Light" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  });

  test("system preference resolves via prefers-color-scheme", async ({ page }) => {
    await login(page);
    await page.emulateMedia({ colorScheme: "dark" });
    await page.goto("/#/");
    await page.getByRole("button", { name: "System" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");

    await page.emulateMedia({ colorScheme: "light" });
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  });
});
