import { expect, test } from "./helpers/coverage";
import { login } from "./helpers/auth";
import { api, get, post } from "./helpers/api";

async function createNote(projectId: string, title: string, body: string) {
  return post(`/api/v1/projects/${projectId}/documents`, {
    owner_kind: "project",
    owner_id: projectId,
    kind: "note",
    title,
    body,
    links: [],
  });
}

const revisions = (projectId: string, documentId: string) =>
  get(`/api/v1/projects/${projectId}/documents/${documentId}/revisions`);

test("unsafe markdown neither executes nor loads remote images", async ({ page }) => {
  const project = await post("/api/v1/projects", { name: "Unsafe Markdown" });
  const doc = await createNote(
    project.id,
    "Hostile note",
    [
      "<script>window.__pwned = 'script'</script>",
      `<img src="https://remote.invalid/raw.png" onerror="window.__pwned = 'img'">`,
      "[click me](javascript:window.__pwned='link')",
      "[encoded](&#106;avascript:window.__pwned='entity')",
      "![remote pixel](https://remote.invalid/pixel.png)",
      "[safe link](https://example.com/docs)",
    ].join("\n\n"),
  );
  const remote: string[] = [];
  const dialogs: string[] = [];
  const consoleErrors: string[] = [];
  page.on("request", (request) => {
    if (request.url().includes("remote.invalid")) remote.push(request.url());
  });
  page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    void dialog.dismiss();
  });
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });

  await login(page);
  await page.goto(`/#/projects/${project.id}/documents/${doc.id}`);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: "Hostile note" })).toBeVisible();

  // The script body is visible only if the tag was rendered as text.
  await expect(main.getByText(/window\.__pwned = 'script'/)).toBeVisible();
  await expect(main.getByText("[image not shown: remote pixel]")).toBeVisible();
  await expect(main.locator("img")).toHaveCount(0);
  await expect(main.getByRole("link", { name: /click me/ })).toHaveCount(0);
  await expect(main.getByRole("link", { name: /encoded/ })).toHaveCount(0);
  await main.getByText("click me").click();
  const safe = main.getByRole("link", { name: /safe link/ });
  await expect(safe).toHaveAttribute("href", "https://example.com/docs");
  await expect(safe).toHaveAttribute("rel", "noopener noreferrer");

  expect(await page.evaluate(() => (window as { __pwned?: string }).__pwned)).toBeUndefined();
  expect(remote).toEqual([]);
  expect(dialogs).toEqual([]);
  expect(consoleErrors).toEqual([]);
});

test("a document is written, previewed and revised in the browser", async ({ page }) => {
  const project = await post("/api/v1/projects", { name: "Doc Editor" });

  await login(page);
  await page.goto(`/#/projects/${project.id}/knowledge`);
  await page.getByRole("link", { name: "New document" }).click();
  await page.getByLabel("Title", { exact: true }).fill("Release checklist");
  await page.getByLabel("Body", { exact: true }).fill("# Steps\n\n- [x] build\n- [ ] tag");
  await page.getByRole("tab", { name: "Preview" }).click();
  await expect(page.getByRole("checkbox", { name: "Done", exact: true })).toBeChecked();
  await expect(page.getByRole("checkbox", { name: "Not done" })).not.toBeChecked();
  await page.getByRole("tab", { name: "Write" }).click();
  await page.getByLabel("Links", { exact: true }).fill("https://example.com/release");
  await page.getByRole("button", { name: "Create document" }).click();

  await expect(page.getByRole("heading", { name: "Release checklist" })).toBeVisible();
  await expect(page.getByText(/^Revision 1 ·/)).toBeVisible();
  await expect(page.getByRole("link", { name: /example\.com\/release/ })).toBeVisible();

  await page.getByRole("link", { name: "New revision" }).click();
  await expect(page.getByLabel("Body", { exact: true })).toHaveValue(
    "# Steps\n\n- [x] build\n- [ ] tag",
  );
  await page.getByLabel("Body", { exact: true }).fill("# Steps\n\n- [x] build\n- [x] tag");
  await page.getByRole("button", { name: "Save revision" }).click();
  await expect(page.getByText(/^Revision 2 ·/)).toBeVisible();

  const documentId = new URL(page.url()).hash.match(/documents\/([^/?]+)/)![1]!;
  const saved = await revisions(project.id, documentId);
  expect(saved.items.map((revision: { number: number }) => revision.number)).toEqual([2, 1]);
  expect(saved.items[0].links).toEqual(["https://example.com/release"]);
});

test("concurrent revision keeps the draft and adds no revision", async ({ page }) => {
  const project = await post("/api/v1/projects", { name: "Doc Conflict" });
  const doc = await createNote(project.id, "Shared notes", "first");

  await login(page);
  await page.goto(`/#/projects/${project.id}/documents/${doc.id}/edit`);
  const body = page.getByLabel("Body", { exact: true });
  await expect(body).toHaveValue("first");

  await api(
    "POST",
    `/api/v1/projects/${project.id}/documents/${doc.id}/revisions`,
    { body: "second, from elsewhere", links: [] },
    { ifMatch: 1 },
  );
  await body.fill("my draft");
  await page.getByRole("button", { name: "Save revision" }).click();

  const conflict = page.getByRole("region", { name: "A newer revision was saved" });
  await expect(conflict).toBeVisible();
  await expect(conflict.getByText("my draft")).toBeVisible();
  await expect(conflict.getByText("second, from elsewhere")).toBeVisible();
  const kept = await revisions(project.id, doc.id);
  expect(kept.items.map((revision: { body: string }) => revision.body)).toEqual([
    "second, from elsewhere",
    "first",
  ]);
  expect((await get(`/api/v1/projects/${project.id}/documents/${doc.id}`)).revision).toBe(2);

  await conflict.getByRole("button", { name: "Save anyway" }).click();
  await expect(page.getByText(/^Revision 3 ·/)).toBeVisible();
  const saved = await revisions(project.id, doc.id);
  expect(saved.items[0]).toMatchObject({ number: 3, body: "my draft" });
});
