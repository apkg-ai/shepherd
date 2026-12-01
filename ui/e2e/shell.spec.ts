import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";

test.describe("scaffold shell", () => {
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
