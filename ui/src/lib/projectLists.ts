import { getListClaimsQueryKey, listClaims } from "../api/generated/claims/claims";
import { getListEpicsQueryKey, listEpics } from "../api/generated/epics/epics";
import { getListTasksQueryKey, listTasks } from "../api/generated/tasks/tasks";
import { MAX_PAGE, useAllPages } from "./paging";

export const useAllTasks = (projectId: string) =>
  useAllPages(getListTasksQueryKey(projectId), (cursor, signal) =>
    listTasks(projectId, { cursor, limit: MAX_PAGE }, { signal }),
  );

export const useAllEpics = (projectId: string) =>
  useAllPages(getListEpicsQueryKey(projectId), (cursor, signal) =>
    listEpics(projectId, { cursor, limit: MAX_PAGE }, { signal }),
  );

export const useActiveClaims = (projectId: string) =>
  useAllPages(getListClaimsQueryKey(projectId, { active: true }), (cursor, signal) =>
    listClaims(projectId, { active: true, cursor, limit: MAX_PAGE }, { signal }),
  );
