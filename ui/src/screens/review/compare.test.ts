import { describe, expect, it } from "vitest";
import { makeDocumentRevision } from "../../test/fixtures";
import { compareByDocument } from "./compare";

const rev = (id: string, documentId: string, number: number) =>
  makeDocumentRevision({ id, document_id: documentId, number });

describe("compareByDocument", () => {
  it("pairs one revision per document as changed, added, removed or unchanged", () => {
    const [a1, a2, b1, c1] = [
      rev("a1", "a", 1),
      rev("a2", "a", 2),
      rev("b1", "b", 1),
      rev("c1", "c", 1),
    ];

    expect(compareByDocument([a1, c1, b1], [a2, b1])).toEqual([
      { documentId: "a", changes: [{ kind: "changed", before: a1, after: a2 }] },
      { documentId: "b", changes: [{ kind: "unchanged", revision: b1 }] },
      { documentId: "c", changes: [{ kind: "removed", before: c1 }] },
    ]);
    expect(compareByDocument([], [a1])).toEqual([
      { documentId: "a", changes: [{ kind: "added", after: a1 }] },
    ]);
  });

  it("keeps every revision when a document is cited more than once", () => {
    const [a1, a2, a3, a4] = [
      rev("a1", "a", 1),
      rev("a2", "a", 2),
      rev("a3", "a", 3),
      rev("a4", "a", 4),
    ];

    expect(compareByDocument([a2, a1], [a4, a3, a1])).toEqual([
      {
        documentId: "a",
        changes: [
          { kind: "unchanged", revision: a1 },
          { kind: "changed", before: a2, after: a3 },
          { kind: "added", after: a4 },
        ],
      },
    ]);
    expect(compareByDocument([a1, a2, a3], [a4])).toEqual([
      {
        documentId: "a",
        changes: [
          { kind: "changed", before: a1, after: a4 },
          { kind: "removed", before: a2 },
          { kind: "removed", before: a3 },
        ],
      },
    ]);
  });
});
