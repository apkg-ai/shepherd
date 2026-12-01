import { useGetDocument, useGetDocumentRevision } from "../../../api/generated/documents/documents";
import type { Task } from "../../../api/generated/model/task";

/** The selected plan revision and its document, for display and reporting. */
export function useSelectedPlan(projectId: string, task: Task) {
  const selectedId = task.selected_plan_revision_ids[0];
  const revision = useGetDocumentRevision(projectId, selectedId ?? "", {
    query: { enabled: Boolean(selectedId) },
  });
  const document = useGetDocument(projectId, revision.data?.document_id ?? "", {
    query: { enabled: Boolean(revision.data) },
  });
  return { selectedId, revision, document };
}
