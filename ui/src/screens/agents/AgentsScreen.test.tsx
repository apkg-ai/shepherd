import { http, HttpResponse } from "msw";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Actor } from "../../api/generated/model/actor";
import { makeActor, makePage } from "../../test/fixtures";
import { problemResponse, projectListHandler, sessionHandler } from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const TOKEN = "shp_agent_0123456789abcdef";
const builder = makeActor({ id: "a1", kind: "agent", label: "builder" });
const retired = makeActor({ id: "a2", kind: "agent", label: "retired", revoked: true });

interface Post {
  key: string | null;
  body: unknown;
}

function agentsDaemon(initial: Actor[]) {
  const state = { agents: initial };
  const posts: Post[] = [];
  const record = async (request: Request) =>
    posts.push({ key: request.headers.get("idempotency-key"), body: await request.json() });
  const handlers = [
    sessionHandler(),
    http.get("/api/v1/agents", () => HttpResponse.json(makePage(state.agents))),
  ];
  return { state, posts, record, handlers };
}

describe("AgentsScreen", () => {
  it("lists agents with their status", async () => {
    renderRoute("/settings/agents", { handlers: agentsDaemon([builder, retired]).handlers });

    const list = await screen.findByRole("list", { name: "Agents" });
    const rows = within(list).getAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("builder");
    expect(within(rows[0]!).getByText("Active")).toBeInTheDocument();
    expect(within(rows[1]!).getByText("Revoked")).toBeInTheDocument();
    expect(within(rows[1]!).queryByRole("button")).not.toBeInTheDocument();
  });

  it("explains agents when there are none", async () => {
    renderRoute("/settings/agents", { handlers: agentsDaemon([]).handlers });

    expect(await screen.findByText("No agents yet")).toBeInTheDocument();
    expect(screen.getByText(/Issue a token to let an external agent/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New agent" })).toBeInTheDocument();
  });

  it("new token shown once: copied from the dialog, gone after closing, never stored", async () => {
    const user = userEvent.setup();
    const daemon = agentsDaemon([]);
    renderRoute("/settings/agents", {
      handlers: [
        ...daemon.handlers,
        http.post("/api/v1/agents", async ({ request }) => {
          await daemon.record(request);
          const actor = makeActor({ id: "a3", kind: "agent", label: "helper" });
          daemon.state.agents = [actor];
          return HttpResponse.json({ actor, token: TOKEN }, { status: 201 });
        }),
      ],
    });
    await user.click(await screen.findByRole("button", { name: "New agent" }));
    const dialog = screen.getByRole("dialog", { name: "New agent" });
    await user.type(within(dialog).getByLabelText("Name"), "helper");
    await user.click(within(dialog).getByRole("button", { name: "Issue token" }));

    const issued = await screen.findByRole("dialog", { name: "Copy the agent's token" });
    expect(within(issued).getByLabelText("Agent token")).toHaveTextContent(TOKEN);
    expect(issued).toHaveTextContent("This is the only time the token for helper is shown.");
    expect(within(issued).getByRole("button", { name: "Copy token" })).toBeInTheDocument();
    expect(daemon.posts).toEqual([{ key: null, body: { label: "helper" } }]);

    await user.click(within(issued).getByRole("button", { name: "I copied it" }));

    expect(await screen.findByText("helper")).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(TOKEN);
    const stored = [localStorage, sessionStorage].flatMap((storage) =>
      Object.keys(storage).map((key) => storage.getItem(key)),
    );
    expect(stored.join("")).not.toContain(TOKEN);

    await user.click(screen.getAllByRole("button", { name: "New agent" })[0]!);
    const reopened = screen.getByRole("dialog", { name: "New agent" });
    expect(within(reopened).getByLabelText("Name")).toHaveValue("");
  });

  it("shows the daemon's verdict on a name", async () => {
    const user = userEvent.setup();
    const daemon = agentsDaemon([]);
    renderRoute("/settings/agents", {
      handlers: [
        ...daemon.handlers,
        http.post("/api/v1/agents", () =>
          problemResponse(422, "validation_error", {
            errors: [{ field: "/label", message: "label must not be blank" }],
          }),
        ),
      ],
    });
    await user.click(await screen.findByRole("button", { name: "New agent" }));
    const dialog = screen.getByRole("dialog", { name: "New agent" });
    await user.type(within(dialog).getByLabelText("Name"), "x");
    await user.click(within(dialog).getByRole("button", { name: "Issue token" }));

    expect(await within(dialog).findByText("label must not be blank")).toBeInTheDocument();
  });

  it("revoke invalidates claims in the UI: refreshes everything on screen", async () => {
    const user = userEvent.setup();
    const daemon = agentsDaemon([builder]);
    renderRoute("/settings/agents", {
      handlers: [
        ...daemon.handlers,
        http.post("/api/v1/agents/a1/revoke", async ({ request }) => {
          await daemon.record(request);
          daemon.state.agents = [{ ...builder, revoked: true }];
          return HttpResponse.json({ ok: true });
        }),
      ],
    });
    await user.click(await screen.findByRole("button", { name: "Revoke builder" }));
    const dialog = screen.getByRole("dialog", { name: "Revoke builder?" });
    expect(dialog).toHaveTextContent("active claims are released");
    await user.type(within(dialog).getByRole("textbox"), "Leaked token");
    await user.click(within(dialog).getByRole("button", { name: "Revoke" }));

    expect(await screen.findByText("Revoked")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(daemon.posts[0]!.body).toEqual({ reason: "Leaked token" });
    expect(daemon.posts[0]!.key).toMatch(/^[0-9a-f-]{36}$/);
  });

  it("explains an agent revoked meanwhile", async () => {
    const user = userEvent.setup();
    renderRoute("/settings/agents", {
      handlers: [
        ...agentsDaemon([builder]).handlers,
        http.post("/api/v1/agents/a1/revoke", () => problemResponse(409, "terminal")),
      ],
    });
    await user.click(await screen.findByRole("button", { name: "Revoke builder" }));
    const dialog = screen.getByRole("dialog", { name: "Revoke builder?" });
    await user.type(within(dialog).getByRole("textbox"), "Leaked token");
    await user.click(within(dialog).getByRole("button", { name: "Revoke" }));

    expect(await within(dialog).findByText("This agent is already revoked.")).toBeInTheDocument();
  });

  it("is reachable from the header once signed in", async () => {
    const user = userEvent.setup();
    const { router } = renderRoute("/", {
      handlers: [...agentsDaemon([]).handlers, projectListHandler([])],
    });

    const nav = await screen.findByRole("navigation", { name: "Main" });
    await user.click(within(nav).getByRole("link", { name: "Agents" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings/agents"));
  });
});
