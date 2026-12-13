import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { get, post } from "./helpers/api";

test("an ended session asks to sign in over the page and keeps the draft", async ({
  page,
  context,
}) => {
  const project = await post("/api/v1/projects", { name: "Session End" });
  const goal = await post(`/api/v1/projects/${project.id}/goals`, { title: "Before" });
  await login(page);
  await page.goto(`/#/projects/${project.id}/goals/${goal.id}/edit`);
  const title = page.getByLabel("Title");
  await title.fill("Kept through sign-in");

  await context.clearCookies();
  await page.getByRole("button", { name: "Save changes" }).click();

  const dialog = page.getByRole("dialog", { name: "Sign in to continue" });
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  const token = dialog.getByLabel("Owner token");
  await token.fill(process.env["SHEPHERD_OWNER_TOKEN"]!);
  await dialog.getByRole("button", { name: "Sign in" }).click();
  await expect(dialog).toBeHidden();
  await expect(title).toHaveValue("Kept through sign-in");

  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("heading", { name: "Kept through sign-in" })).toBeVisible();
  expect((await get(`/api/v1/projects/${project.id}/goals/${goal.id}`)).title).toBe(
    "Kept through sign-in",
  );
  const stored = await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
  expect(stored).not.toContain(process.env["SHEPHERD_OWNER_TOKEN"]!);
});
