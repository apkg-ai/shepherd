import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import type { Page } from "@playwright/test";

const baseURL = process.env["PLAYWRIGHT_BASE_URL"] ?? "http://127.0.0.1:7543";

async function api(method: string, path: string, body?: object, ifMatch?: number) {
  const res = await fetch(`${baseURL}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${process.env["SHEPHERD_OWNER_TOKEN"]!}`,
      "Content-Type": "application/json",
      "Idempotency-Key": crypto.randomUUID(),
      ...(ifMatch !== undefined && { "If-Match": `"${ifMatch}"` }),
    },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`${method} ${path} failed: ${res.status} ${await res.text()}`);
  return res.status === 204 ? null : res.json();
}

async function seedPair(projectId: string, title: string) {
  const goal = await api("POST", `/api/v1/projects/${projectId}/goals`, { title });
  const epic = (suffix: string) =>
    api("POST", `/api/v1/projects/${projectId}/epics`, {
      goal_id: goal.id,
      title: `${title} ${suffix}`,
    });
  const [source, target] = [await epic("source"), await epic("target")];
  const link = () =>
    api("POST", `/api/v1/projects/${projectId}/dependencies`, {
      level: "epic",
      dependent_id: target.id,
      prerequisite_id: source.id,
    });
  return { goalId: goal.id as string, link, dependency: await link() };
}

async function removeEdge(page: Page, dependencyId: string) {
  const edge = page.getByTestId(`rf__edge-${dependencyId}`);
  await edge.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Remove dependency" });
  await dialog.getByRole("button", { name: "Remove" }).click();
  await expect(dialog).toBeHidden();
  await expect(edge).toHaveCount(0);
}

test.describe("dependency edges", () => {
  let projectId: string;

  test.beforeAll(async () => {
    projectId = (await api("POST", "/api/v1/projects", { name: "Edge Test" })).id;
  });

  test("removing an edge sends its revision and the edge disappears", async ({ page }) => {
    const { goalId, dependency } = await seedPair(projectId, "Remove");
    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);

    await expect(page.getByTestId(`rf__edge-${dependency.id}`)).toBeAttached();
    await removeEdge(page, dependency.id);
  });

  test("an edge recreated elsewhere is removed by its new id", async ({ page }) => {
    const { goalId, dependency, link } = await seedPair(projectId, "Recreate");
    await login(page);
    await page.goto(`/#/projects/${projectId}/goals/${goalId}`);
    await expect(page.getByTestId(`rf__edge-${dependency.id}`)).toBeAttached();

    await api(
      "DELETE",
      `/api/v1/projects/${projectId}/dependencies/${dependency.id}`,
      undefined,
      dependency.revision,
    );
    const recreated = await link();

    // Same endpoints, new id: the refetch must replace the edge, not keep the stale one.
    await expect(async () => {
      await page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
      await expect(page.getByTestId(`rf__edge-${recreated.id}`)).toBeAttached({ timeout: 500 });
    }).toPass({ timeout: 15_000 });
    await expect(page.getByTestId(`rf__edge-${dependency.id}`)).toHaveCount(0);

    await removeEdge(page, recreated.id);
  });
});
