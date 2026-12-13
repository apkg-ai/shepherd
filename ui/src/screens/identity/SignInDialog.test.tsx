import { http, HttpResponse } from "msw";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { FakeEventSource } from "../../test/fakeEventSource";
import { makeBrowserSession, makeGoal, makePage, makeProject } from "../../test/fixtures";
import { goalListHandler, problemResponse, projectHandler } from "../../test/msw";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });

/** The daemon's session: valid until `end()`, valid again after a sign-in. */
function daemonSession() {
  const state = { signedIn: true, csrf: "old-csrf", signIns: 0 };
  const handlers = [
    http.get("/api/v1/session", () =>
      state.signedIn
        ? HttpResponse.json(makeBrowserSession({ csrf_token: state.csrf }))
        : problemResponse(401, "unauthenticated"),
    ),
    http.post("/api/v1/session", async ({ request }) => {
      state.signIns++;
      const { owner_token } = (await request.json()) as { owner_token: string };
      if (owner_token !== "owner-secret") return problemResponse(401, "unauthenticated");
      state.signedIn = true;
      state.csrf = "fresh-csrf";
      return HttpResponse.json(makeBrowserSession({ csrf_token: state.csrf }), { status: 201 });
    }),
  ];
  return { state, handlers, end: () => (state.signedIn = false) };
}

async function signInDialog() {
  return screen.findByRole("dialog", { name: "Sign in to continue" });
}

describe("SignInDialog", () => {
  it("a session that ends mid-edit asks to sign in over the page and keeps the draft", async () => {
    const user = userEvent.setup();
    const session = daemonSession();
    const posts: Array<{ csrf: string | null; key: string | null }> = [];
    const created = makeGoal({ id: "g9", project_id: "p1", title: "Boss fights" });
    const { router } = renderRoute("/projects/p1/goals/new", {
      handlers: [
        ...session.handlers,
        projectHandler(project),
        http.post("/api/v1/projects/p1/goals", ({ request }) => {
          posts.push({
            csrf: request.headers.get("x-csrf-token"),
            key: request.headers.get("idempotency-key"),
          });
          return session.state.signedIn
            ? HttpResponse.json(created, { status: 201 })
            : problemResponse(401, "unauthenticated");
        }),
        http.get("/api/v1/projects/:projectId/goals/g9", () => HttpResponse.json(created)),
        http.get("/api/v1/projects/:projectId/epics", () => HttpResponse.json(makePage([]))),
        goalListHandler([]),
      ],
    });
    await user.type(await screen.findByLabelText("Title"), "Boss fights");

    session.end();
    await user.click(screen.getByRole("button", { name: "Create goal" }));

    const dialog = await signInDialog();
    expect(screen.getByLabelText("Title")).toHaveValue("Boss fights");

    const token = within(dialog).getByLabelText("Owner token");
    await user.type(token, "owner-secret");
    await user.click(within(dialog).getByRole("button", { name: "Sign in" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByLabelText("Title")).toHaveValue("Boss fights");

    await user.click(screen.getByRole("button", { name: "Create goal" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1/goals/g9"));
    expect(posts.map((post) => post.csrf)).toEqual(["old-csrf", "fresh-csrf"]);
    expect(posts[1]!.key).toBe(posts[0]!.key);
  });

  it("notices an ended session on an idle page through the change feed", async () => {
    const user = userEvent.setup();
    const session = daemonSession();
    const { router } = renderRoute("/projects/p1", {
      handlers: [...session.handlers, projectHandler(project), goalListHandler([])],
    });
    await screen.findByRole("heading", { name: "Space Game" });

    session.end();
    act(() => FakeEventSource.latest().fail());

    const dialog = await signInDialog();
    await user.keyboard("{Escape}");
    expect(dialog).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Close" })).not.toBeInTheDocument();

    await user.click(within(dialog).getByRole("link", { name: "Go to the sign-in page instead" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/login"));
  });

  it("keeps asking after a wrong token, with the field cleared", async () => {
    const user = userEvent.setup();
    const session = daemonSession();
    renderRoute("/projects/p1", {
      handlers: [...session.handlers, projectHandler(project), goalListHandler([])],
    });
    await screen.findByRole("heading", { name: "Space Game" });
    session.end();
    act(() => FakeEventSource.latest().fail());
    const dialog = await signInDialog();

    const token = within(dialog).getByLabelText("Owner token");
    await user.type(token, "wrong");
    await user.click(within(dialog).getByRole("button", { name: "Sign in" }));

    expect(await within(dialog).findByText("Invalid or expired token.")).toBeInTheDocument();
    expect(token).toHaveValue("");
    expect(session.state.signIns).toBe(1);
  });
});
