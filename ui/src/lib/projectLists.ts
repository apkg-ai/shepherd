import { getListClaimsQueryKey, listClaims } from "../api/generated/claims/claims";
import { getListDocumentsQueryKey, listDocuments } from "../api/generated/documents/documents";
import { getListEpicsQueryKey, listEpics } from "../api/generated/epics/epics";
import { getListTasksQueryKey, listTasks } from "../api/generated/tasks/tasks";
import { MAX_PAGE, useAllPages } from "./paging";

export const useAllTasks = (projectId: string, enabled = true) =>
  useAllPages(
    getListTasksQueryKey(projectId),
    (cursor, signal) => listTasks(projectId, { cursor, limit: MAX_PAGE }, { signal }),
    enabled,
  );

export const useAllEpics = (projectId: string, enabled = true) =>
  useAllPages(
    getListEpicsQueryKey(projectId),
    (cursor, signal) => listEpics(projectId, { cursor, limit: MAX_PAGE }, { signal }),
    enabled,
  );

export const useAllDocuments = (projectId: string, enabled = true) =>
  useAllPages(
    getListDocumentsQueryKey(projectId),
    (cursor, signal) => listDocuments(projectId, { cursor, limit: MAX_PAGE }, { signal }),
    enabled,
  );

export const useActiveClaims = (projectId: string) =>
  useAllPages(getListClaimsQueryKey(projectId, { active: true }), (cursor, signal) =>
    listClaims(projectId, { active: true, cursor, limit: MAX_PAGE }, { signal }),
  );
