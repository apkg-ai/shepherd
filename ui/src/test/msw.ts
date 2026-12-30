import { setupServer } from "msw/node";
import { http, HttpResponse } from "msw";
import { getSystemMock } from "../api/generated/system/system.msw";
import type { BrowserSession } from "../api/generated/model/browserSession";
import type { ProblemDetail, ValidationErrorDetail } from "../api/problem";
import { makeBrowserSession, makePage } from "./fixtures";
import type { Project } from "../api/generated/model/project";
import type { Goal } from "../api/generated/model/goal";
import type { Epic } from "../api/generated/model/epic";
import type { Task } from "../api/generated/model/task";
import type { TaskType } from "../api/generated/model/taskType";
import type { Graph } from "../api/generated/model/graph";
import type { Dependency } from "../api/generated/model/dependency";
import type { Actor } from "../api/generated/model/actor";
import type { Document } from "../api/generated/model/document";
import type { DocumentRevision } from "../api/generated/model/documentRevision";
import type { Review } from "../api/generated/model/review";
import type { Session } from "../api/generated/model/session";
import type { Submission } from "../api/generated/model/submission";
import type { Claim } from "../api/generated/model/claim";
import { makeDependency, makeGraph } from "./fixtures";

// Empty pages for the sidebar count and the overview panel; per-test handlers take precedence.
export const server = setupServer(
  ...getSystemMock(),
  http.get("/api/v1/projects/:projectId/epics", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/tasks", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/goals", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/task-types", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/documents", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/submissions", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/claims", () => HttpResponse.json(makePage([]))),
  http.get("/api/v1/projects/:projectId/epics/:epicId/learnings", () =>
    HttpResponse.json(makePage([])),
  ),
  http.get("/api/v1/agents", () => HttpResponse.json(makePage([]))),
);

export function problemResponse(
  status: number,
  slug: string,
  options: { title?: string; detail?: string; errors?: ValidationErrorDetail[] } = {},
) {
  const problem: ProblemDetail = {
    type: `urn:shepherd:error:${slug}`,
    title: options.title ?? slug,
    status,
    ...(options.detail !== undefined && { detail: options.detail }),
    ...(options.errors !== undefined && { errors: options.errors }),
  };
  return HttpResponse.json(problem, {
    status,
    headers: { "Content-Type": "application/problem+json" },
  });
}

export function sessionHandler(overrides?: Partial<BrowserSession>) {
  return http.get("/api/v1/session", () => HttpResponse.json(makeBrowserSession(overrides)));
}

export function expiredSessionHandler() {
  return http.get("/api/v1/session", () => problemResponse(401, "unauthenticated"));
}

/** Serves `items` in cursor pages of at most `pageSize`, as the API's keyset lists do. */
export function pagedListHandler<T>(path: string, items: T[], pageSize = 50) {
  return http.get(path, ({ request }) => {
    const params = new URL(request.url).searchParams;
    const start = Number(params.get("cursor") ?? 0);
    const end = start + Math.min(Number(params.get("limit") ?? 50), pageSize);
    return HttpResponse.json(
      makePage(items.slice(start, end), end < items.length ? String(end) : undefined),
    );
  });
}

export function projectListHandler(projects: Project[]) {
  return http.get("/api/v1/projects", () => HttpResponse.json(makePage(projects)));
}

export function projectHandler(project: Project) {
  return http.get(`/api/v1/projects/${project.id}`, () => HttpResponse.json(project));
}

export function goalListHandler(goals: Goal[]) {
  return http.get("/api/v1/projects/:projectId/goals", () => HttpResponse.json(makePage(goals)));
}

export function goalHandler(goal: Goal) {
  return http.get(`/api/v1/projects/:projectId/goals/${goal.id}`, () => HttpResponse.json(goal));
}

export function epicListHandler(epics: Epic[]) {
  return http.get("/api/v1/projects/:projectId/epics", () => HttpResponse.json(makePage(epics)));
}

export function epicHandler(epic: Epic) {
  return http.get(`/api/v1/projects/:projectId/epics/${epic.id}`, () => HttpResponse.json(epic));
}

export function taskListHandler(tasks: Task[]) {
  return http.get("/api/v1/projects/:projectId/tasks", () => HttpResponse.json(makePage(tasks)));
}

export function taskHandler(task: Task) {
  return http.get(`/api/v1/projects/:projectId/tasks/${task.id}`, () => HttpResponse.json(task));
}

/** Claims filtered by the list's `active` and `task_id` queries, in cursor pages. */
export function claimListHandler(claims: Claim[], pageSize = 50) {
  return http.get("*/api/v1/projects/:projectId/claims", ({ request }) => {
    const params = new URL(request.url).searchParams;
    const matches = claims.filter(
      (claim) =>
        (params.get("active") !== "true" || claim.status === "active") &&
        (!params.get("task_id") || claim.task_id === params.get("task_id")),
    );
    const start = Number(params.get("cursor") ?? 0);
    const end = start + Math.min(Number(params.get("limit") ?? 50), pageSize);
    return HttpResponse.json(
      makePage(matches.slice(start, end), end < matches.length ? String(end) : undefined),
    );
  });
}

export function taskTypeListHandler(taskTypes: TaskType[]) {
  return http.get("/api/v1/projects/:projectId/task-types", () =>
    HttpResponse.json(makePage(taskTypes)),
  );
}

export function goalGraphHandler(graph?: Graph) {
  return http.get("*/api/v1/projects/:projectId/goals/:goalId/graph", () =>
    HttpResponse.json(graph ?? makeGraph()),
  );
}

export function epicGraphHandler(graph?: Graph) {
  return http.get("*/api/v1/projects/:projectId/epics/:epicId/graph", () =>
    HttpResponse.json(graph ?? makeGraph({ level: "task" })),
  );
}

export function createDependencyHandler(dep?: Dependency) {
  return http.post("*/api/v1/projects/:projectId/dependencies", () =>
    HttpResponse.json(dep ?? makeDependency(), { status: 201 }),
  );
}

export function deleteDependencyHandler() {
  return http.delete(
    "*/api/v1/projects/:projectId/dependencies/:dependencyId",
    () => new HttpResponse(null, { status: 204 }),
  );
}

/** Documents filtered by the list's owner and kind query, as the API does. */
export function documentListHandler(documents: Document[]) {
  return http.get("*/api/v1/projects/:projectId/documents", ({ request }) => {
    const params = new URL(request.url).searchParams;
    const matches = documents.filter(
      (document) =>
        (!params.get("owner_kind") || document.owner_kind === params.get("owner_kind")) &&
        (!params.get("owner_id") || document.owner_id === params.get("owner_id")) &&
        (!params.get("kind") || document.kind === params.get("kind")),
    );
    return HttpResponse.json(makePage(matches));
  });
}

export function documentHandler(document: Document) {
  return http.get(`*/api/v1/projects/:projectId/documents/${document.id}`, () =>
    HttpResponse.json(document),
  );
}

/** Revisions newest first, in pages of `pageSize`. */
export function revisionListHandler(
  documentId: string,
  revisions: DocumentRevision[],
  pageSize = 50,
) {
  const sorted = [...revisions].sort((a, b) => b.number - a.number);
  return pagedListHandler(
    `*/api/v1/projects/:projectId/documents/${documentId}/revisions`,
    sorted,
    pageSize,
  );
}

export function revisionHandlers(revisions: DocumentRevision[]) {
  return revisions.map((revision) =>
    http.get(`*/api/v1/projects/:projectId/document-revisions/${revision.id}`, () =>
      HttpResponse.json(revision),
    ),
  );
}

export function agentListHandler(agents: Actor[] = []) {
  return http.get("*/api/v1/agents", () => HttpResponse.json(makePage(agents)));
}

/** Submissions filtered by the list's query, in the order given (the API's is newest first). */
export function submissionListHandler(submissions: Submission[], pageSize = 50) {
  return http.get("*/api/v1/projects/:projectId/submissions", ({ request }) => {
    const params = new URL(request.url).searchParams;
    const matches = submissions.filter((submission) =>
      (["task_id", "status", "kind", "policy"] as const).every(
        (key) => !params.get(key) || submission[key] === params.get(key),
      ),
    );
    const start = Number(params.get("cursor") ?? 0);
    const end = start + Math.min(Number(params.get("limit") ?? 50), pageSize);
    return HttpResponse.json(
      makePage(matches.slice(start, end), end < matches.length ? String(end) : undefined),
    );
  });
}

export function submissionHandler(submission: Submission) {
  return http.get(`*/api/v1/projects/:projectId/submissions/${submission.id}`, () =>
    HttpResponse.json(submission),
  );
}

/** Reviews for every submission; any submission not listed has none. */
export function reviewListHandler(reviews: Review[]) {
  return http.get("*/api/v1/projects/:projectId/submissions/:submissionId/reviews", ({ params }) =>
    HttpResponse.json(
      makePage(reviews.filter((review) => review.submission_id === params.submissionId)),
    ),
  );
}

/** A task's work sessions, one page. */
export function taskSessionListHandler(sessions: Session[]) {
  return http.get("*/api/v1/projects/:projectId/tasks/:taskId/sessions", ({ params }) =>
    HttpResponse.json(makePage(sessions.filter((session) => session.task_id === params.taskId))),
  );
}
