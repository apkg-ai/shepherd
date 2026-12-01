import type { DocumentRevision } from "../../api/generated/model/documentRevision";

export type Change =
  | { kind: "added"; after: DocumentRevision }
  | { kind: "removed"; before: DocumentRevision }
  | { kind: "unchanged"; revision: DocumentRevision }
  | { kind: "changed"; before: DocumentRevision; after: DocumentRevision };

export interface DocumentChanges {
  documentId: string;
  changes: Change[];
}

const byNumber = (a: DocumentRevision, b: DocumentRevision) => a.number - b.number;

/**
 * Every cited revision of both submissions, grouped by document. Revisions
 * cited by both are unchanged; the rest pair up oldest to oldest, and any
 * left over were added or removed.
 */
export function compareByDocument(
  before: readonly DocumentRevision[],
  after: readonly DocumentRevision[],
): DocumentChanges[] {
  const documentIds = [...new Set([...after, ...before].map((r) => r.document_id))];
  return documentIds.map((documentId) => {
    const old = before.filter((r) => r.document_id === documentId);
    const now = after.filter((r) => r.document_id === documentId);
    const shared = new Set(old.filter((r) => now.some((n) => n.id === r.id)).map((r) => r.id));
    const removed = old.filter((r) => !shared.has(r.id)).sort(byNumber);
    const added = now.filter((r) => !shared.has(r.id)).sort(byNumber);
    const changes: Change[] = now
      .filter((r) => shared.has(r.id))
      .sort(byNumber)
      .map((revision) => ({ kind: "unchanged", revision }));
    for (let i = 0; i < Math.max(removed.length, added.length); i++) {
      const was = removed[i];
      const is = added[i];
      if (was && is) changes.push({ kind: "changed", before: was, after: is });
      else if (is) changes.push({ kind: "added", after: is });
      else if (was) changes.push({ kind: "removed", before: was });
    }
    return { documentId, changes };
  });
}
