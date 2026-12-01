import {
  getListDocumentsQueryKey,
  listDocuments,
} from "../../../api/generated/documents/documents";
import type { Document } from "../../../api/generated/model/document";
import { MAX_PAGE, useAllPages } from "../../../lib/paging";

export const isExecuteOutput = (document: Document) =>
  document.kind === "finding" || document.kind === "handoff";

/** Every document the task owns, across all pages. */
export function useTaskOutputs(projectId: string, taskId: string, enabled: boolean) {
  const params = { owner_kind: "task", owner_id: taskId } as const;
  return useAllPages(
    getListDocumentsQueryKey(projectId, params),
    (cursor, signal) =>
      listDocuments(projectId, { ...params, cursor, limit: MAX_PAGE }, { signal }),
    enabled,
  );
}

/**
 * The checked documents, each cited at its latest revision in the current
 * list, so what is shown and what is sent cannot drift apart.
 */
export function citedOutputs(
  documents: readonly Document[] | undefined,
  checked: ReadonlySet<string>,
) {
  const cited = (documents ?? []).filter((document) => checked.has(document.id));
  return {
    revisionIds: cited.map((document) => document.latest_revision_id),
    hasOutput: cited.some(isExecuteOutput),
  };
}
