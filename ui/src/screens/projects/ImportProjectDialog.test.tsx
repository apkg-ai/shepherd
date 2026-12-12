import { http, HttpResponse, type RequestHandler } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { makePage } from "../../test/fixtures";
import { problemResponse, sessionHandler } from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

interface Received {
  contentType: string | null;
  key: string | null;
  body: string;
}

function importHandler(respond: (call: number) => Response) {
  const received: Received[] = [];
  const handler = http.post("/api/v1/imports", async ({ request }) => {
    received.push({
      contentType: request.headers.get("content-type"),
      key: request.headers.get("idempotency-key"),
      body: await request.text(),
    });
    return respond(received.length);
  });
  return { received, handler };
}

const exportFile = (body = '{"format":"shepherd-export"}', name = "space-game.json") =>
  new File([body], name, { type: "application/json" });

async function openImport(handlers: RequestHandler[] = []) {
  const user = userEvent.setup();
  let registryReads = 0;
  const rendered = renderRoute("/", {
    handlers: [
      sessionHandler(),
      http.get("/api/v1/projects", () => {
        registryReads++;
        return HttpResponse.json(makePage([]));
      }),
      ...handlers,
    ],
  });
  await user.click((await screen.findAllByRole("button", { name: "Import project" }))[0]!);
  const dialog = screen.getByRole("dialog", { name: "Import a project" });
  return { user, dialog, ...rendered, registryReads: () => registryReads };
}

describe("ImportProjectDialog", () => {
  it("uploads the chosen file as is and links to the imported project", async () => {
    const projectId = crypto.randomUUID();
    const { received, handler } = importHandler(() =>
      HttpResponse.json({ project_id: projectId, id_map: [] }, { status: 201 }),
    );
    const { user, dialog, router, registryReads } = await openImport([handler]);
    expect(within(dialog).getByRole("button", { name: "Import" })).toBeDisabled();

    await user.upload(within(dialog).getByLabelText("Export file"), exportFile());
    await user.click(within(dialog).getByRole("button", { name: "Import" }));

    const done = await within(dialog).findByRole("status");
    expect(done).toHaveTextContent("The project was imported.");
    expect(received).toHaveLength(1);
    expect(received[0]!.contentType).toBe("application/json");
    expect(received[0]!.key).toMatch(/^[0-9a-f-]{36}$/);
    expect(received[0]!.body).toBe('{"format":"shepherd-export"}');
    await waitFor(() => expect(registryReads()).toBe(2));

    await user.click(within(done).getByRole("link", { name: "Open the imported project" }));
    await waitFor(() => expect(router.state.location.pathname).toBe(`/projects/${projectId}`));
  });

  it("lists every problem of an invalid export", async () => {
    const { handler } = importHandler(() =>
      problemResponse(422, "invalid_import", {
        errors: [
          { field: "/records/3/title", message: "must not be empty" },
          { field: "", message: "unsupported format version" },
        ],
      }),
    );
    const { user, dialog } = await openImport([handler]);

    await user.upload(within(dialog).getByLabelText("Export file"), exportFile());
    await user.click(within(dialog).getByRole("button", { name: "Import" }));

    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent("This file is not a valid Shepherd export:");
    const items = within(alert).getAllByRole("listitem");
    expect(items.map((item) => item.textContent)).toEqual([
      "/records/3/title must not be empty",
      "/ unsupported format version",
    ]);
  });

  it("retries the same file with its key and gives a newly chosen file a new one", async () => {
    const { received, handler } = importHandler(() =>
      problemResponse(408, "import_timeout", { detail: "the upload stalled" }),
    );
    const { user, dialog } = await openImport([handler]);
    const input = within(dialog).getByLabelText("Export file");
    const submit = within(dialog).getByRole("button", { name: "Import" });

    await user.upload(input, exportFile());
    await user.click(submit);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "The upload stalled, so nothing was imported. Try again.",
    );
    await user.click(submit);
    await waitFor(() => expect(received).toHaveLength(2));
    await user.upload(input, exportFile("{}", "other.json"));
    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();
    await user.click(submit);
    await waitFor(() => expect(received).toHaveLength(3));

    expect(received[1]!.key).toBe(received[0]!.key);
    expect(received[2]!.key).not.toBe(received[0]!.key);
  });

  it.each([
    [413, "payload_too_large", "A record in this file is larger than 2 MiB"],
    [507, "insufficient_storage", "The daemon ran out of disk space"],
    [409, "idempotency_conflict", "This upload was already sent with different content"],
    [400, "malformed_request", "expected value at line 1"],
  ])("explains a %i", async (status, slug, message) => {
    const { handler } = importHandler(() =>
      problemResponse(status, slug, { detail: "expected value at line 1" }),
    );
    const { user, dialog } = await openImport([handler]);

    await user.upload(within(dialog).getByLabelText("Export file"), exportFile());
    await user.click(within(dialog).getByRole("button", { name: "Import" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(message);
  });

  it("forgets the chosen file when closed", async () => {
    const { user, dialog } = await openImport();
    await user.upload(within(dialog).getByLabelText("Export file"), exportFile());

    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await user.click(screen.getAllByRole("button", { name: "Import project" })[0]!);

    const reopened = screen.getByRole("dialog", { name: "Import a project" });
    expect(within(reopened).getByRole("button", { name: "Import" })).toBeDisabled();
  });
});
