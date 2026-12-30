import { http, HttpResponse } from "msw";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Document } from "../../api/generated/model/document";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import {
  problemResponse,
  projectHandler,
  revisionHandlers,
  revisionListHandler,
  sessionHandler,
} from "../../test/msw";
import { makeDocument, makeDocumentRevision, makePage, makeProject } from "../../test/fixtures";
import { renderRoute } from "../../test/test-utils";

const project = makeProject({ id: "p1", name: "Space Game" });
const memoryOffProject = makeProject({
  id: "p1",
  name: "Space Game",
  settings: { ...project.settings, memory: false },
});

const r1 = makeDocumentRevision({
  id: "r1",
  document_id: "m1",
  number: 1,
  body: "Vault decision only.\n",
});
const r2 = makeDocumentRevision({
  id: "r2",
  document_id: "m1",
  number: 2,
  body: "Vault decision.\nIdempotency convention.\n",
});
const r3 = makeDocumentRevision({
  id: "r3",
  document_id: "m1",
  number: 3,
  body: "Vault decision.\nIdempotency convention.\nWarmup pitfall.\n",
});

function memoryDocument(revision: number, latestRevisionId: string): Document {
  return makeDocument({
    id: "m1",
    project_id: "p1",
    owner_kind: "project",
    owner_id: "p1",
    kind: "memory",
    title: "Project memory",
    revision,
    latest_revision_id: latestRevisionId,
  });
}

/** Serves the documents list (memory query and section query) and the memory's revisions. */
function knowledgeHandlers({
  memory,
  revisions = [],
  documents = [],
  actor = project,
}: {
  memory?: Document;
  revisions?: DocumentRevision[];
  documents?: Document[];
  actor?: typeof project;
}) {
  const all = memory ? [...documents, memory] : documents;
  return [
    sessionHandler(),
    projectHandler(actor),
    http.get("*/api/v1/projects/:projectId/documents", ({ request }) => {
      const params = new URL(request.url).searchParams;
      const matches = all.filter(
        (document) =>
          (!params.get("owner_kind") || document.owner_kind === params.get("owner_kind")) &&
          (!params.get("owner_id") || document.owner_id === params.get("owner_id")) &&
          (!params.get("kind") || document.kind === params.get("kind")),
      );
      return HttpResponse.json(makePage(matches));
    }),
    ...(memory ? revisionHandlers(revisions) : []),
    ...(memory ? [revisionListHandler(memory.id, revisions)] : []),
  ];
}

const memoryRegion = () => screen.findByRole("region", { name: "Project memory" });

describe("ProjectMemory", () => {
  it("offers to write the memory when none exists", async () => {
    renderRoute("/projects/p1/knowledge", { handlers: knowledgeHandlers({}) });

    const region = await memoryRegion();
    expect(await within(region).findByText(/No project memory yet/)).toBeInTheDocument();
    const create = within(region).getByRole("link", { name: "Write the project memory" });
    expect(create.getAttribute("href")).toContain("kind=memory");
    expect(create.getAttribute("href")).toContain("owner_kind=project");
  });

  it("says there is nothing to compare with a single revision", async () => {
    const memory = memoryDocument(1, "r1");
    let revisionListReads = 0;
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents/m1/revisions", () => {
          revisionListReads++;
          return HttpResponse.json(makePage([r1]));
        }),
        ...knowledgeHandlers({ memory, revisions: [r1] }),
      ],
    });

    const region = await memoryRegion();
    expect(
      await within(region).findByText("Only one revision so far: nothing to compare."),
    ).toBeInTheDocument();
    expect(within(region).getByRole("link", { name: "Project memory" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/m1",
    );
    expect(within(region).getByRole("link", { name: "New revision" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/m1/edit",
    );
    // The short-circuit saves the request: a single revision's list is never fetched.
    expect(revisionListReads).toBe(0);
  });

  it("compares the latest revision with the previous one by default and with a chosen one", async () => {
    const user = userEvent.setup();
    const memory = memoryDocument(3, "r3");
    renderRoute("/projects/p1/knowledge", {
      handlers: knowledgeHandlers({ memory, revisions: [r1, r2, r3] }),
    });

    const region = await memoryRegion();
    expect(await within(region).findByText("Revision 2 → revision 3")).toBeInTheDocument();
    expect(region.querySelector("ins")).toHaveTextContent("Warmup pitfall");

    await user.selectOptions(
      within(region).getByLabelText("Compare the latest revision with"),
      "r1",
    );

    expect(await within(region).findByText("Revision 1 → revision 3")).toBeInTheDocument();
    expect(region.querySelector("del")).toHaveTextContent("Vault decision only");
    expect(region.querySelector("ins")).toHaveTextContent("Warmup pitfall");
  });

  it("compares only with revisions older than the latest shown", async () => {
    // Another client wrote revision 3 after this page loaded revision 2 as latest.
    const memory = memoryDocument(2, "r2");
    const newer = makeDocumentRevision({
      id: "r4",
      document_id: "m1",
      number: 4,
      body: "Written after this page loaded.\n",
    });
    renderRoute("/projects/p1/knowledge", {
      handlers: knowledgeHandlers({ memory, revisions: [r1, r2, r3, newer] }),
    });

    const region = await memoryRegion();
    expect(await within(region).findByText("Revision 1 → revision 2")).toBeInTheDocument();
    const select = within(region).getByLabelText("Compare the latest revision with");
    expect(within(select).getByRole("option", { name: /Revision 1/ })).toBeInTheDocument();
    expect(within(select).queryByRole("option", { name: /Revision 3/ })).toBeNull();
    expect(within(select).queryByRole("option", { name: /Revision 4/ })).toBeNull();
  });

  it("does not repeat the memory document in the documents list", async () => {
    const memory = memoryDocument(1, "r1");
    const brief = makeDocument({
      id: "d1",
      project_id: "p1",
      owner_kind: "project",
      owner_id: "p1",
      kind: "brief",
      title: "Product brief",
    });
    renderRoute("/projects/p1/knowledge", {
      handlers: knowledgeHandlers({ memory, revisions: [r1], documents: [brief] }),
    });

    const documents = await screen.findByRole("region", { name: "Project documents" });
    await within(documents).findByRole("link", { name: /Product brief/ });
    expect(within(documents).queryByText("Project memory")).toBeNull();
    expect(
      within(await memoryRegion()).getByRole("link", { name: "Project memory" }),
    ).toBeInTheDocument();
  });

  it("notes when memory is off", async () => {
    renderRoute("/projects/p1/knowledge", {
      handlers: knowledgeHandlers({ actor: memoryOffProject }),
    });

    const region = await memoryRegion();
    expect(
      await within(region).findByText(/Memory is off for this project: tasks do not receive/),
    ).toBeInTheDocument();
  });

  it("reports a memory list that fails and retries", async () => {
    const user = userEvent.setup();
    let reads = 0;
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents", ({ request }) => {
          if (new URL(request.url).searchParams.get("kind") !== "memory") {
            return HttpResponse.json(makePage([]));
          }
          return ++reads === 1
            ? problemResponse(500, "internal", { title: "Memory unavailable" })
            : HttpResponse.json(makePage([]));
        }),
        ...knowledgeHandlers({}),
      ],
    });

    const region = await memoryRegion();
    expect(await within(region).findByRole("alert")).toHaveTextContent("Memory unavailable");
    await user.click(within(region).getByRole("button", { name: "Retry" }));
    expect(await within(region).findByText(/No project memory yet/)).toBeInTheDocument();
  });

  it("reports a latest revision that fails to load", async () => {
    const memory = memoryDocument(2, "r2");
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/document-revisions/r2", () =>
          problemResponse(500, "internal", { title: "Revision unavailable" }),
        ),
        ...knowledgeHandlers({ memory, revisions: [r1, r2] }),
      ],
    });

    const region = await memoryRegion();
    expect(await within(region).findByRole("alert")).toHaveTextContent("Revision unavailable");
    expect(within(region).getByRole("button", { name: "Retry" })).toBeInTheDocument();
    expect(within(region).queryByText("Changes")).toBeNull();
  });

  it("reports a revisions list that fails in the Changes block", async () => {
    const memory = memoryDocument(2, "r2");
    renderRoute("/projects/p1/knowledge", {
      handlers: [
        http.get("*/api/v1/projects/:projectId/documents/m1/revisions", () =>
          problemResponse(500, "internal", { title: "Revisions unavailable" }),
        ),
        ...knowledgeHandlers({ memory, revisions: [r1, r2] }),
      ],
    });

    const region = await memoryRegion();
    expect(await within(region).findByRole("alert")).toHaveTextContent("Revisions unavailable");
    expect(within(region).getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});
