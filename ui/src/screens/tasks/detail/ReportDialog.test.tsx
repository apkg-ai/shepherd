import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router";
import { http, HttpResponse } from "msw";
import { getGetProjectQueryKey } from "../../../api/generated/projects/projects";
import type { Project } from "../../../api/generated/model/project";
import type { ProjectSettings } from "../../../api/generated/model/projectSettings";
import type { ReportInput } from "../../../api/generated/model/reportInput";
import { documentListHandler, problemResponse, projectHandler, server } from "../../../test/msw";
import { makeDocument, makePage, makeProject, makeTask } from "../../../test/fixtures";
import { createQueryClient } from "../../../lib/queryClient";
import { ReportDialog } from "./ReportDialog";
import "../../../i18n";

const finding = makeDocument({
  id: "f1",
  owner_kind: "task",
  owner_id: "t1",
  kind: "finding",
  title: "Benchmarks",
  revision: 2,
  latest_revision_id: "fr2",
});
const note = makeDocument({
  id: "n1",
  owner_kind: "task",
  owner_id: "t1",
  kind: "note",
  title: "Scratch notes",
  latest_revision_id: "nr1",
});

const memoryOff: ProjectSettings = {
  proposal_gate: false,
  planning_required: true,
  plan_review: "human",
  work_review: "human",
  memory: false,
};

function renderDialog(
  props: Partial<Parameters<typeof ReportDialog>[0]> & {
    task?: ReturnType<typeof makeTask>;
    taskResponse?: () => Response;
    project?: ReturnType<typeof makeProject>;
  },
) {
  const {
    task = makeTask({ id: "t1" }),
    taskResponse,
    project = makeProject({ id: "p1" }),
    ...rest
  } = props;
  server.use(
    http.get("/api/v1/projects/p1/tasks/t1", taskResponse ?? (() => HttpResponse.json(task))),
    projectHandler(project),
  );
  const onSubmit = vi.fn<(input: ReportInput) => void>();
  const client = createQueryClient({ onMutationError: () => {} });
  client.setDefaultOptions({ queries: { retry: false, gcTime: 0 } });
  const view = render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ReportDialog
          projectId="p1"
          taskId="t1"
          phase="execute"
          outcome="succeeded"
          busy={false}
          errors={{}}
          onSubmit={onSubmit}
          onCancel={() => {}}
          {...rest}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { onSubmit, client, dialog: screen.getByRole("dialog"), unmount: view.unmount };
}

describe("ReportDialog", () => {
  it("a plan report without a selected plan explains and cannot be sent", async () => {
    const user = userEvent.setup();
    const { dialog } = renderDialog({ phase: "plan" });

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "No plan is selected. Select a plan revision in the Plan section before reporting success.",
    );
    await user.type(within(dialog).getByLabelText("Summary"), "Planned");
    expect(within(dialog).getByRole("button", { name: "Submit report" })).toBeDisabled();
  });

  it("an execute report cites checked documents at their latest revision", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([note, finding]));
    const { dialog, onSubmit } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    const submit = within(dialog).getByRole("button", { name: "Submit report" });
    await user.click(await within(dialog).findByRole("checkbox", { name: /Scratch notes/ }));
    expect(submit).toBeDisabled();
    await user.click(within(dialog).getByRole("checkbox", { name: /Benchmarks · revision 2/ }));
    expect(submit).toBeEnabled();
    await user.type(within(dialog).getByLabelText("Links"), "https://ci.example/run/1");
    await user.click(submit);

    expect(onSubmit).toHaveBeenCalledWith({
      outcome: "succeeded",
      summary: "Implemented",
      document_revision_ids: ["nr1", "fr2"],
      links: ["https://ci.example/run/1"],
    });
  });

  it("unchecking the only output disables sending again", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([finding]));
    const { dialog } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    const box = await within(dialog).findByRole("checkbox", { name: /Benchmarks/ });
    await user.click(box);
    await user.click(box);
    expect(within(dialog).getByRole("button", { name: "Submit report" })).toBeDisabled();
  });

  it("an execute report with no finding or handoff points to writing one", async () => {
    server.use(documentListHandler([note]));
    const { dialog } = renderDialog({});

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "A successful report needs a finding or handoff written for this task.",
    );
    expect(within(dialog).getByRole("link", { name: "Write a finding" })).toHaveAttribute(
      "href",
      "/projects/p1/documents/new?owner_kind=task&owner_id=t1&kind=finding",
    );
  });

  it("refuses unsafe links before sending, and a failure cites no documents", async () => {
    const user = userEvent.setup();
    const { dialog, onSubmit } = renderDialog({ outcome: "failed" });

    await user.type(within(dialog).getByLabelText("Summary"), "Stuck");
    await user.type(within(dialog).getByLabelText("Failure reason"), "API missing");
    const links = within(dialog).getByLabelText("Links");
    await user.type(links, "ftp://files.example/log");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    expect(
      within(dialog).getByText(
        "“ftp://files.example/log” is not an http(s) link without credentials.",
      ),
    ).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();

    await user.clear(links);
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith({
      outcome: "failed",
      summary: "Stuck",
      failure_reason: "API missing",
      document_revision_ids: [],
      links: [],
    });
  });

  it("an execute report sends its pull request and shows the server's error on it", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([finding]));
    const { dialog, onSubmit } = renderDialog({
      errors: { pull_request_url: "must be provided for a task type that requires a pull request" },
    });

    expect(within(dialog).getByText(/must be provided for a task type/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /Benchmarks/ }));
    const pullRequest = within(dialog).getByLabelText("Pull request");
    await user.type(pullRequest, "ftp://git.example/pr/7");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).not.toHaveBeenCalled();

    await user.clear(pullRequest);
    await user.type(pullRequest, "https://git.example/pr/7");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith({
      outcome: "succeeded",
      summary: "Implemented",
      document_revision_ids: ["fr2"],
      links: [],
      pull_request_url: "https://git.example/pr/7",
    });
  });

  it("a plan report asks for no pull request", () => {
    renderDialog({ phase: "plan" });
    expect(screen.queryByLabelText("Pull request")).not.toBeInTheDocument();
  });

  it("shows server errors about cited documents", () => {
    const { dialog } = renderDialog({
      outcome: "failed",
      errors: { document_revision_ids: "must reference task-owned revisions" },
    });

    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "must reference task-owned revisions",
    );
  });

  it("explains a document list that fails to load", async () => {
    server.use(
      http.get("*/api/v1/projects/:projectId/documents", () =>
        problemResponse(500, "internal", { title: "Storage down" }),
      ),
    );
    const { dialog } = renderDialog({});

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Storage down");
  });

  it("a plan report whose task fails to load explains and retries", async () => {
    const user = userEvent.setup();
    let reads = 0;
    const { dialog } = renderDialog({
      phase: "plan",
      taskResponse: () =>
        ++reads === 1
          ? problemResponse(500, "internal", { title: "Task unavailable" })
          : HttpResponse.json(makeTask({ id: "t1" })),
    });

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Task unavailable");
    await user.click(within(dialog).getByRole("button", { name: "Retry" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("No plan is selected.");
  });

  it("lists outputs beyond the first page of task documents", async () => {
    const user = userEvent.setup();
    server.use(
      http.get("*/api/v1/projects/:projectId/documents", ({ request }) =>
        HttpResponse.json(
          new URL(request.url).searchParams.get("cursor")
            ? makePage([finding])
            : makePage([note], "next"),
        ),
      ),
    );
    const { dialog, onSubmit } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /Benchmarks/ }));
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({ document_revision_ids: ["fr2"] }),
    );
  });

  it("a refreshed list keeps the check and cites the revision it shows", async () => {
    const user = userEvent.setup();
    let current = finding;
    server.use(
      http.get("*/api/v1/projects/:projectId/documents", () =>
        HttpResponse.json(makePage([current])),
      ),
    );
    const { dialog, onSubmit, client } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /revision 2/ }));
    current = { ...finding, revision: 3, latest_revision_id: "fr3" };
    await act(() => client.invalidateQueries());

    const box = await within(dialog).findByRole("checkbox", { name: /revision 3/ });
    expect(box).toBeChecked();
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({ document_revision_ids: ["fr3"] }),
    );
  });

  it("names the dialog after the outcome", () => {
    renderDialog({ outcome: "failed" });
    expect(screen.getByRole("dialog", { name: "Report failure" })).toBeInTheDocument();
  });

  it("shows the learnings field on an execute success when memory is on", async () => {
    const { dialog } = renderDialog({});
    expect(await within(dialog).findByLabelText("Learnings (optional)")).toBeInTheDocument();
  });

  it("hides the learnings field when memory is off", async () => {
    const { dialog, client } = renderDialog({
      project: makeProject({ id: "p1", settings: memoryOff }),
    });
    await waitFor(() =>
      expect(client.getQueryState(getGetProjectQueryKey("p1"))?.status).toBe("success"),
    );
    expect(within(dialog).queryByLabelText("Learnings (optional)")).not.toBeInTheDocument();
  });

  it("hides the learnings field on failure reports and plan reports", async () => {
    const failure = renderDialog({ outcome: "failed" });
    await waitFor(() =>
      expect(failure.client.getQueryState(getGetProjectQueryKey("p1"))?.status).toBe("success"),
    );
    expect(within(failure.dialog).queryByLabelText("Learnings (optional)")).not.toBeInTheDocument();
    failure.unmount();

    const plan = renderDialog({ phase: "plan" });
    await waitFor(() =>
      expect(plan.client.getQueryState(getGetProjectQueryKey("p1"))?.status).toBe("success"),
    );
    expect(within(plan.dialog).queryByLabelText("Learnings (optional)")).not.toBeInTheDocument();
  });

  it("sends the learnings trimmed and omits the key when blank", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([finding]));
    const { dialog, onSubmit } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /Benchmarks/ }));
    const learnings = await within(dialog).findByLabelText("Learnings (optional)");
    await user.type(learnings, "  Keep retries idempotent.  ");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({ learnings: "Keep retries idempotent." }),
    );

    onSubmit.mockClear();
    await user.clear(learnings);
    await user.type(learnings, "   ");
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith({
      outcome: "succeeded",
      summary: "Implemented",
      document_revision_ids: ["fr2"],
      links: [],
    });
  });

  it("blocks a learnings value over 4,000 characters with the too-long message", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([finding]));
    const { dialog, onSubmit } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /Benchmarks/ }));
    const learnings = await within(dialog).findByLabelText("Learnings (optional)");
    await user.click(learnings);
    await user.paste("x".repeat(4_001));
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    expect(
      await within(dialog).findByText("Learnings can be at most 4000 characters."),
    ).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("clears the too-long message when the field is emptied and resubmitted", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([finding]));
    const { dialog, onSubmit } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /Benchmarks/ }));
    const learnings = await within(dialog).findByLabelText("Learnings (optional)");
    await user.click(learnings);
    await user.paste("x".repeat(4_001));
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(
      await within(dialog).findByText("Learnings can be at most 4000 characters."),
    ).toBeInTheDocument();

    await user.clear(learnings);
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));

    expect(
      within(dialog).queryByText("Learnings can be at most 4000 characters."),
    ).not.toBeInTheDocument();
    expect(onSubmit).toHaveBeenCalledWith({
      outcome: "succeeded",
      summary: "Implemented",
      document_revision_ids: ["fr2"],
      links: [],
    });
  });

  it("keeps a typed draft when memory is turned off mid-report", async () => {
    const user = userEvent.setup();
    server.use(documentListHandler([finding]));
    const { dialog, onSubmit, client } = renderDialog({});

    await user.type(within(dialog).getByLabelText("Summary"), "Implemented");
    await user.click(await within(dialog).findByRole("checkbox", { name: /Benchmarks/ }));
    const learnings = await within(dialog).findByLabelText("Learnings (optional)");
    await user.type(learnings, "Keep retries idempotent.");

    // Memory is turned off while the owner is typing.
    const cached = client.getQueryData<Project>(getGetProjectQueryKey("p1"))!;
    act(() =>
      client.setQueryData(getGetProjectQueryKey("p1"), {
        ...cached,
        settings: { ...cached.settings, memory: false },
      }),
    );

    expect(within(dialog).getByLabelText("Learnings (optional)")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Submit report" }));
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({ learnings: "Keep retries idempotent." }),
    );
  });

  it("shows the server's learnings error on the field", async () => {
    const { dialog } = renderDialog({ errors: { learnings: "must not be blank" } });
    expect(await within(dialog).findByText("must not be blank")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Learnings (optional)")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
  });
});
