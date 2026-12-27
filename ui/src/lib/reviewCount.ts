import { useQuery } from "@tanstack/react-query";
import { getListEpicsQueryKey, listEpics } from "../api/generated/epics/epics";
import { getListSubmissionsQueryKey, listSubmissions } from "../api/generated/reviews/reviews";
import { getListTasksQueryKey, listTasks } from "../api/generated/tasks/tasks";
import { MAX_PAGE } from "./paging";

export const REVIEW_COUNT_CAP = 100;

interface Page {
  items: unknown[];
  next_cursor?: string;
}

/** Pages stop once the cap is reached, so a long queue costs one request. */
async function countWaiting(
  fetchPage: (cursor: string | undefined) => Promise<Page>,
): Promise<number> {
  let count = 0;
  let cursor: string | undefined;
  do {
    const page = await fetchPage(cursor);
    count += page.items.length;
    cursor = page.next_cursor;
  } while (cursor && count < REVIEW_COUNT_CAP);
  return Math.min(count, REVIEW_COUNT_CAP);
}

/**
 * What the owner must act on: proposed epics and tasks, plus pending submissions
 * under a human policy. Undefined while any count is pending or has failed.
 */
export function useReviewCount(projectId: string): number | undefined {
  const epics = useQuery({
    queryKey: [...getListEpicsQueryKey(projectId, { status: "proposed" }), "count"],
    queryFn: ({ signal }) =>
      countWaiting((cursor) =>
        listEpics(projectId, { status: "proposed", cursor, limit: MAX_PAGE }, { signal }),
      ),
  });
  const tasks = useQuery({
    queryKey: [...getListTasksQueryKey(projectId, { status: "proposed" }), "count"],
    queryFn: ({ signal }) =>
      countWaiting((cursor) =>
        listTasks(projectId, { status: "proposed", cursor, limit: MAX_PAGE }, { signal }),
      ),
  });
  const submissions = useQuery({
    queryKey: [
      ...getListSubmissionsQueryKey(projectId, { status: "pending", policy: "human" }),
      "count",
    ],
    queryFn: ({ signal }) =>
      countWaiting((cursor) =>
        listSubmissions(
          projectId,
          { status: "pending", policy: "human", cursor, limit: MAX_PAGE },
          { signal },
        ),
      ),
  });

  const counts = [epics, tasks, submissions];
  if (counts.some((query) => query.isPending || query.isError)) return undefined;
  return Math.min(
    counts.reduce((sum, query) => sum + (query.data ?? 0), 0),
    REVIEW_COUNT_CAP,
  );
}
