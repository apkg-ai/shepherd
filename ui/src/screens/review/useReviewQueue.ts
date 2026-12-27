import { useQueries, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  getGetEpicQueryOptions,
  getListEpicsQueryKey,
  listEpics,
} from "../../api/generated/epics/epics";
import { getGetGoalQueryOptions } from "../../api/generated/goals/goals";
import { getListSubmissionsQueryKey, listSubmissions } from "../../api/generated/reviews/reviews";
import {
  getGetTaskQueryOptions,
  getListTasksQueryKey,
  listTasks,
} from "../../api/generated/tasks/tasks";
import type { Submission } from "../../api/generated/model/submission";
import { MAX_PAGE, useAllPages } from "../../lib/paging";
import { submissionPath } from "./paths";

export type QueueTab = "proposals" | "plans" | "work";
export type PolicyFilter = "human" | "agent" | "all";

export interface ReviewRow {
  id: string;
  kind: "epicProposal" | "taskProposal" | "plan" | "work";
  title: string | undefined;
  to: string;
  reviewer: "human" | "agent";
  producerId?: string;
  since: string;
  epicId?: string;
  goalId?: string;
  taskId?: string;
}

export const QUEUE_CAP = 1000;

/** The API lists newest first, so every page is read and the oldest QUEUE_CAP are kept. */
function usePendingSubmissions(projectId: string) {
  return useQuery({
    queryKey: [...getListSubmissionsQueryKey(projectId, { status: "pending" }), "queue"],
    queryFn: async ({ signal }) => {
      const items: Submission[] = [];
      let cursor: string | undefined;
      do {
        const page = await listSubmissions(
          projectId,
          { status: "pending", cursor, limit: MAX_PAGE },
          { signal },
        );
        items.push(...page.items);
        cursor = page.next_cursor;
      } while (cursor);
      items.sort((a, b) => Date.parse(a.created_at) - Date.parse(b.created_at));
      return { items: items.slice(0, QUEUE_CAP), capped: items.length > QUEUE_CAP };
    },
  });
}

export interface ReviewQueue {
  status: "pending" | "error" | "ready";
  error?: unknown;
  retry: () => void;
  capped: boolean;
  tabs: Record<QueueTab, ReviewRow[]>;
  counts: Record<PolicyFilter, number>;
}

const EMPTY_TABS: Record<QueueTab, ReviewRow[]> = { proposals: [], plans: [], work: [] };
const ZERO_COUNTS: Record<PolicyFilter, number> = { human: 0, agent: 0, all: 0 };

/** One failing source errors every tab, because the counts need them all. */
export function useReviewQueue(projectId: string, policy: PolicyFilter): ReviewQueue {
  const submissions = usePendingSubmissions(projectId);
  const epics = useAllPages(
    getListEpicsQueryKey(projectId, { status: "proposed" }),
    (cursor, signal) =>
      listEpics(projectId, { status: "proposed", cursor, limit: MAX_PAGE }, { signal }),
  );
  const tasks = useAllPages(
    getListTasksQueryKey(projectId, { status: "proposed" }),
    (cursor, signal) =>
      listTasks(projectId, { status: "proposed", cursor, limit: MAX_PAGE }, { signal }),
  );

  const sources = [submissions, epics, tasks];
  const failed = sources.filter((source) => source.isError);
  const retry = () => {
    for (const source of failed) void source.refetch();
  };
  const capped = submissions.data?.capped ?? false;

  if (failed.length > 0) {
    return {
      status: "error",
      error: failed[0]?.error,
      retry,
      capped,
      tabs: EMPTY_TABS,
      counts: ZERO_COUNTS,
    };
  }
  if (sources.some((source) => source.isPending)) {
    return { status: "pending", retry, capped, tabs: EMPTY_TABS, counts: ZERO_COUNTS };
  }

  const rows: ReviewRow[] = [];
  for (const submission of submissions.data?.items ?? []) {
    // No-review work is accepted on report, so a pending submission never carries it.
    if (submission.policy === "none") continue;
    rows.push({
      id: submission.id,
      kind: submission.kind,
      title: undefined,
      to: submissionPath(projectId, submission.id),
      reviewer: submission.policy,
      producerId: submission.producer_id,
      since: submission.created_at,
      taskId: submission.task_id,
    });
  }
  for (const epic of epics.data ?? []) {
    rows.push({
      id: epic.id,
      kind: "epicProposal",
      title: epic.title,
      to: `/projects/${projectId}/epics/${epic.id}`,
      reviewer: "human",
      since: epic.created_at,
      goalId: epic.goal_id,
    });
  }
  for (const task of tasks.data ?? []) {
    rows.push({
      id: task.id,
      kind: "taskProposal",
      title: task.title,
      to: `/projects/${projectId}/tasks/${task.id}`,
      reviewer: "human",
      since: task.created_at,
      epicId: task.epic_id,
    });
  }

  const visible = rows.filter((row) => policy === "all" || row.reviewer === policy);
  const oldestFirst = (a: ReviewRow, b: ReviewRow) => Date.parse(a.since) - Date.parse(b.since);
  return {
    status: "ready",
    retry,
    capped,
    tabs: {
      proposals: visible
        .filter((row) => row.kind === "epicProposal" || row.kind === "taskProposal")
        .sort(oldestFirst),
      plans: visible.filter((row) => row.kind === "plan").sort(oldestFirst),
      work: visible.filter((row) => row.kind === "work").sort(oldestFirst),
    },
    counts: {
      human: rows.filter((row) => row.reviewer === "human").length,
      agent: rows.filter((row) => row.reviewer === "agent").length,
      all: rows.length,
    },
  };
}

export interface RowContext {
  title: string | undefined;
  epicTitle?: string;
  goalTitle?: string;
}

/** Deduplicated ids read through the generated query options, so detail pages share the cache. */
export function useRowContext(
  projectId: string,
  rows: ReviewRow[],
): (row: ReviewRow) => RowContext {
  const { t } = useTranslation();
  const taskIds = [...new Set(rows.flatMap((row) => (row.taskId ? [row.taskId] : [])))];
  const taskQueries = useQueries({
    queries: taskIds.map((id) => getGetTaskQueryOptions(projectId, id)),
  });
  const epicIds = [
    ...new Set([
      ...rows.flatMap((row) => (row.epicId ? [row.epicId] : [])),
      ...taskQueries.flatMap((query) => (query.data ? [query.data.epic_id] : [])),
    ]),
  ];
  const epicQueries = useQueries({
    queries: epicIds.map((id) => getGetEpicQueryOptions(projectId, id)),
  });
  const goalIds = [
    ...new Set([
      ...rows.flatMap((row) => (row.goalId ? [row.goalId] : [])),
      ...epicQueries.flatMap((query) => (query.data ? [query.data.goal_id] : [])),
    ]),
  ];
  const goalQueries = useQueries({
    queries: goalIds.map((id) => getGetGoalQueryOptions(projectId, id)),
  });

  const taskById = new Map(taskIds.map((id, index) => [id, taskQueries[index]]));
  const epicById = new Map(epicIds.map((id, index) => [id, epicQueries[index]]));
  const goalById = new Map(goalIds.map((id, index) => [id, goalQueries[index]]));

  return (row) => {
    const task = row.taskId ? taskById.get(row.taskId) : undefined;
    const epicId = row.epicId ?? task?.data?.epic_id;
    const epic = epicId ? epicById.get(epicId) : undefined;
    const goalId = row.goalId ?? epic?.data?.goal_id;
    const goal = goalId ? goalById.get(goalId) : undefined;
    return {
      title:
        row.title ??
        task?.data?.title ??
        (task?.isLoadingError ? t("review.queue.taskUnavailable") : undefined),
      ...(epic?.data ? { epicTitle: epic.data.title } : {}),
      ...(goal?.data ? { goalTitle: goal.data.title } : {}),
    };
  };
}
