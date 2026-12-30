import {
  useQuery,
  type InfiniteData,
  type QueryClient,
  type QueryKey,
} from "@tanstack/react-query";
import { getListGoalsQueryKey, listGoals } from "../api/generated/goals/goals";
import { getListTaskTypesQueryKey, listTaskTypes } from "../api/generated/task-types/task-types";
import { getListAgentsQueryKey, listAgents } from "../api/generated/identity/identity";

interface CursorPage<T> {
  items: T[];
  next_cursor?: string;
}

export const MAX_PAGE = 200;

export const cursorPaging = {
  initialPageParam: undefined,
  getNextPageParam: (page: { next_cursor?: string }) => page.next_cursor,
};

export function loadedItems<T>(data: InfiniteData<CursorPage<T>, unknown> | undefined): T[] {
  return data?.pages.flatMap((page) => page.items) ?? [];
}

/** Every item of a list, for views that need the whole set: graph nodes, selectors, lookups. */
export function useAllPages<T>(
  listKey: QueryKey,
  fetchPage: (cursor: string | undefined, signal: AbortSignal) => Promise<CursorPage<T>>,
  enabled = true,
) {
  return useQuery({
    enabled,
    queryKey: [...listKey, "all"],
    queryFn: async ({ signal }) => {
      const items: T[] = [];
      let cursor: string | undefined;
      do {
        const page = await fetchPage(cursor, signal);
        items.push(...page.items);
        cursor = page.next_cursor;
      } while (cursor);
      return items;
    },
  });
}

export const useAllGoals = (projectId: string, enabled = true) =>
  useAllPages(
    getListGoalsQueryKey(projectId),
    (cursor, signal) => listGoals(projectId, { cursor, limit: MAX_PAGE }, { signal }),
    enabled,
  );

export const useAllTaskTypes = (projectId: string, enabled = true) =>
  useAllPages(
    getListTaskTypesQueryKey(projectId),
    (cursor, signal) => listTaskTypes(projectId, { cursor, limit: MAX_PAGE }, { signal }),
    enabled,
  );

/** Archived types still schedule runs-last tasks, so badge lookups need them too. */
export const useAllTaskTypesIncludingArchived = (projectId: string, enabled = true) =>
  useAllPages(
    getListTaskTypesQueryKey(projectId, { include_archived: true }),
    (cursor, signal) =>
      listTaskTypes(projectId, { cursor, limit: MAX_PAGE, include_archived: true }, { signal }),
    enabled,
  );

export const useAllAgents = () =>
  useAllPages(getListAgentsQueryKey(), (cursor, signal) =>
    listAgents({ cursor, limit: MAX_PAGE }, { signal }),
  );

/** Refreshes a list's plain and infinite reads; Orval prefixes infinite keys with "infinite". */
export function invalidateList(queryClient: QueryClient, listKey: QueryKey) {
  return Promise.all([
    queryClient.invalidateQueries({ queryKey: listKey }),
    queryClient.invalidateQueries({ queryKey: ["infinite", ...listKey] }),
  ]);
}
