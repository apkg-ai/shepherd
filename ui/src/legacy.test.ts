import { describe, expect, it } from "vitest";

const sources = import.meta.glob<string>(
  ["./**/*.{ts,tsx,json}", "!./api/generated/**", "!./legacy.test.ts"],
  { query: "?raw", import: "default", eager: true },
);

// MVP shapes replaced by stable v1: a project-wide review gate, decomposition edges and epics as tasks of type "epic".
const LEGACY = [/review_gate/, /decomposition/i, /\btype\s*(?:=|===|:)\s*["']?epic(?![.\w])/];

describe("stable v1 UI", () => {
  it("has no old review_gate, decomposition or type=epic logic", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(100);
    const hits = Object.entries(sources).flatMap(([path, text]) =>
      LEGACY.filter((pattern) => pattern.test(text)).map((pattern) => `${path}: ${pattern}`),
    );
    expect(hits).toEqual([]);
  });
});
