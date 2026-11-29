import { afterEach, describe, expect, it, vi } from "vitest";
import * as dagre from "@dagrejs/dagre";
import { layoutKey, layoutPositions, ORDER_SWEEP_LIMIT, type LayoutBox } from "./dagreLayout";

vi.mock("@dagrejs/dagre", async (original) => {
  const actual = await original<typeof import("@dagrejs/dagre")>();
  return { ...actual, layout: vi.fn(actual.layout) };
});

const box = (id: string, width = 280, height = 60): LayoutBox => ({ id, width, height });
const boxes = (count: number) => Array.from({ length: count }, (_, i) => box(`n${i}`));

afterEach(() => vi.mocked(dagre.layout).mockClear());

describe("layoutPositions", () => {
  it("returns top-left corners with prerequisites above dependents", () => {
    const positions = layoutPositions(
      [box("a"), box("b", 120, 50)],
      [{ source: "a", target: "b" }],
    );
    const a = positions.get("a")!;
    const b = positions.get("b")!;
    expect(a.y).toBeLessThan(b.y);
    // Both are centred on one column, so the narrower box starts further right.
    expect(b.x - a.x).toBe((280 - 120) / 2);
  });

  it("skips the order sweeps only above the sweep limit", () => {
    layoutPositions(boxes(ORDER_SWEEP_LIMIT), []);
    layoutPositions(boxes(ORDER_SWEEP_LIMIT + 1), []);
    const options = vi.mocked(dagre.layout).mock.calls.map(([, opts]) => opts);
    expect(options).toEqual([
      { disableOptimalOrderHeuristic: false },
      { disableOptimalOrderHeuristic: true },
    ]);
  });
});

describe("layoutKey", () => {
  const edges = [
    { source: "a", target: "b" },
    { source: "b", target: "c" },
  ];

  it("ignores input order", () => {
    expect(layoutKey([box("b"), box("a")], edges)).toBe(
      layoutKey([box("a"), box("b")], edges.toReversed()),
    );
  });

  it("changes with a node, an edge or a size", () => {
    const base = layoutKey([box("a"), box("b")], edges);
    expect(layoutKey([box("a"), box("b"), box("c")], edges)).not.toBe(base);
    expect(layoutKey([box("a"), box("b")], edges.slice(1))).not.toBe(base);
    expect(layoutKey([box("a"), box("b", 400)], edges)).not.toBe(base);
  });
});

describe("dagreLayout.worker", () => {
  it("answers a request with its id and positions", async () => {
    const post = vi.spyOn(window, "postMessage").mockImplementation(() => {});
    await import("./dagreLayout.worker");

    window.dispatchEvent(
      new MessageEvent("message", { data: { id: 7, boxes: [box("a")], edges: [] } }),
    );

    expect(post).toHaveBeenCalledWith({ id: 7, positions: new Map([["a", { x: 0, y: 0 }]]) });
    post.mockRestore();
  });
});
