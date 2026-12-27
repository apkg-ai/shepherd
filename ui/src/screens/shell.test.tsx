import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { getGetHealthMockHandler } from "../api/generated/system/system.msw";
import { makeProject } from "../test/fixtures";
import {
  agentListHandler,
  goalListHandler,
  projectHandler,
  projectListHandler,
  sessionHandler,
} from "../test/msw";
import { renderRoute } from "../test/test-utils";
import styles from "./AppShell.module.css";

const healthy = getGetHealthMockHandler({
  status: "pass",
  version: "0.1.0",
  schema_version: 1,
});

const authed = [healthy, sessionHandler(), projectListHandler([])];

describe("AppShell", () => {
  it("renders the accessible scaffold: skip link, landmarks, brand, theme toggle", async () => {
    renderRoute("/", { handlers: authed });

    expect(screen.getByRole("link", { name: "Skip to content" })).toHaveAttribute("href", "#main");
    expect(screen.getByRole("banner")).toBeInTheDocument();
    expect(screen.getByRole("main")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Shepherd" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Dark" })).toBeInTheDocument();
    await screen.findByRole("heading", { name: "Projects" });
  });

  it("skip link focuses main without navigating", async () => {
    const user = userEvent.setup();
    renderRoute("/", { handlers: authed });

    await user.click(screen.getByRole("link", { name: "Skip to content" }));
    expect(screen.getByRole("main")).toHaveFocus();
    expect(screen.getByRole("heading", { level: 1, name: "Shepherd" })).toBeInTheDocument();
  });

  it("links Projects and Agents in the header nav once signed in", async () => {
    renderRoute("/", { handlers: authed });

    const nav = await screen.findByRole("navigation", { name: "Main" });
    expect(within(nav).getByRole("link", { name: "Projects" })).toHaveAttribute("href", "/");
    expect(within(nav).getByRole("link", { name: "Agents" })).toHaveAttribute(
      "href",
      "/settings/agents",
    );
  });

  it("marks Agents as the current page on its route", async () => {
    renderRoute("/settings/agents", { handlers: [...authed, agentListHandler()] });

    const nav = await screen.findByRole("navigation", { name: "Main" });
    expect(within(nav).getByRole("link", { name: "Agents" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(within(nav).getByRole("link", { name: "Projects" })).not.toHaveAttribute("aria-current");
  });

  it("keeps Projects visually active on project routes without aria-current", async () => {
    renderRoute("/projects/p1", {
      handlers: [
        sessionHandler(),
        projectHandler(makeProject({ id: "p1", name: "Space Game" })),
        goalListHandler([]),
      ],
    });

    const nav = await screen.findByRole("navigation", { name: "Main" });
    const projects = within(nav).getByRole("link", { name: "Projects" });
    expect(projects).toHaveClass(styles.navLinkActive);
    expect(projects).not.toHaveAttribute("aria-current");
  });
});

describe("ProjectListScreen", () => {
  it("shows the empty state with CTA when no projects exist", async () => {
    renderRoute("/", { handlers: authed });

    expect(await screen.findByText("No projects yet")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Create your first project" })).toBeInTheDocument();
  });
});

describe("NotFound", () => {
  it("renders for unknown routes with a way back home", async () => {
    renderRoute("/definitely-not-a-route", { handlers: [healthy] });

    expect(screen.getByText("Page not found")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back home" })).toHaveAttribute("href", "/");
  });
});
