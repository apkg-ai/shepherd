import { useTranslation } from "react-i18next";
import { useGetEpic } from "../../api/generated/epics/epics";
import { useGetTask } from "../../api/generated/tasks/tasks";
import type { DocumentKind } from "../../api/generated/model/documentKind";
import type { DocumentOwnerKind } from "../../api/generated/model/documentOwnerKind";
import type { Task } from "../../api/generated/model/task";

export const DOCUMENT_KINDS: readonly DocumentKind[] = [
  "brief",
  "plan",
  "finding",
  "handoff",
  "note",
  "decision",
];

export const OWNER_KINDS: readonly DocumentOwnerKind[] = ["project", "epic", "task"];

export const documentPath = (projectId: string, documentId: string, revisionId?: string) =>
  `/projects/${projectId}/documents/${documentId}${revisionId ? `?revision=${revisionId}` : ""}`;

export function newDocumentPath(
  projectId: string,
  ownerKind: DocumentOwnerKind,
  ownerId: string,
  kind?: DocumentKind,
) {
  const query = new URLSearchParams({ owner_kind: ownerKind, owner_id: ownerId });
  if (kind) query.set("kind", kind);
  return `/projects/${projectId}/documents/new?${query}`;
}

export function ownerPath(projectId: string, ownerKind: DocumentOwnerKind, ownerId: string) {
  if (ownerKind === "epic") return `/projects/${projectId}/epics/${ownerId}`;
  if (ownerKind === "task") return `/projects/${projectId}/tasks/${ownerId}`;
  return `/projects/${projectId}/knowledge`;
}

export interface DocumentOwner {
  label: string;
  path: string;
  /** Loaded for task owners: plan selection and its allowed actions. */
  task?: Task;
}

/**
 * The project, epic or task a document belongs to, loaded for navigation. A
 * project owner must be this project; any other ID is reported as not found.
 */
export function useDocumentOwner(
  projectId: string,
  ownerKind: DocumentOwnerKind | undefined,
  ownerId: string | undefined,
) {
  const { t } = useTranslation();
  const epic = useGetEpic(projectId, ownerId ?? "", {
    query: { enabled: ownerKind === "epic" && Boolean(ownerId) },
  });
  const task = useGetTask(projectId, ownerId ?? "", {
    query: { enabled: ownerKind === "task" && Boolean(ownerId) },
  });

  if (!ownerKind || !ownerId) return { status: "invalid" as const };
  if (ownerKind === "project") {
    if (ownerId !== projectId) return { status: "invalid" as const };
    const owner: DocumentOwner = {
      label: t("knowledge.screen.title"),
      path: ownerPath(projectId, ownerKind, ownerId),
    };
    return { status: "ready" as const, owner };
  }
  const query = ownerKind === "epic" ? epic : task;
  if (query.isPending) return { status: "pending" as const };
  // A failed background refetch keeps the cached owner, so editors stay mounted.
  if (!query.data) return { status: "error" as const, error: query.error, retry: query.refetch };
  const owner: DocumentOwner = {
    label: query.data.title,
    path: ownerPath(projectId, ownerKind, ownerId),
    ...(ownerKind === "task" && task.data && { task: task.data }),
  };
  return { status: "ready" as const, owner };
}
