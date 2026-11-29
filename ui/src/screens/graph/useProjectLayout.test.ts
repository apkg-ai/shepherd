import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Graph } from "../../api/generated/model/graph";
import { NODE_HEIGHT, NODE_WIDTH } from "../../lib/graphLayout";
import { INLINE_LIMIT } from "../../lib/useGraphLayout";
import { makeDependency, makeGoal, makeGraph, makeGraphNode } from "../../test/fixtures";
import { FakeWorker } from "../../test/fakeWorker";
import { useProjectLayout } from "./useProjectLayout";
import "../../i18n";

const goals = [makeGoal({ id: "g1", title: "One" }), makeGoal({ id: "g2", title: "Two" })];
const toggle = () => {};

function layOut(expandedGoalId: string | null, graph?: Graph) {
  return renderHook(() => useProjectLayout(goals, expandedGoalId, graph, toggle));
}

const size = (nodes: ReturnType<typeof layOut>["result"]["current"]["nodes"], id: string) =>
  nodes.find((n) => n.id === id)!.style;

afterEach(() => vi.unstubAllGlobals());

describe("useProjectLayout", () => {
  it("lays collapsed goals out between the DAG endpoints", () => {
    const { nodes, edges } = layOut(null).result.current;

    expect(nodes.map((n) => n.type)).toEqual([
      "dagEndpoint",
      "goalGroup",
      "goalGroup",
      "dagEndpoint",
    ]);
    expect(size(nodes, "g1")).toEqual({ width: NODE_WIDTH, height: NODE_HEIGHT });
    expect(nodes[1]!.ariaLabel).toBe("Goal: One");
    expect(edges).toHaveLength(4);
  });

  it("sizes the expanded goal to contain its epic graph", () => {
    const graph = makeGraph({
      nodes: [makeGraphNode({ id: "e1" }), makeGraphNode({ id: "e2" })],
      dependencies: [makeDependency({ id: "d1", prerequisite_id: "e1", dependent_id: "e2" })],
    });
    const { nodes, edges } = layOut("g1", graph).result.current;

    const container = size(nodes, "g1") as { width: number; height: number };
    const epics = nodes.filter((n) => n.parentId === "g1");
    expect(epics.map((n) => n.id)).toEqual(["e1", "e2"]);
    for (const epic of epics) {
      expect(epic.position.x + NODE_WIDTH).toBeLessThanOrEqual(container.width);
      expect(epic.position.y + NODE_HEIGHT).toBeLessThanOrEqual(container.height);
    }
    expect(epics[0]!.position.y).toBeLessThan(epics[1]!.position.y);
    expect(size(nodes, "g2")).toEqual({ width: NODE_WIDTH, height: NODE_HEIGHT });
    expect(edges.map((e) => e.id)).toContain("d1");
  });

  it("keeps the expanded goal collapsed until a large epic graph lays out", async () => {
    vi.stubGlobal("Worker", FakeWorker);
    const epics = Array.from({ length: INLINE_LIMIT + 1 }, (_, i) =>
      makeGraphNode({ id: `e${i}` }),
    );
    const { result } = layOut("g1", makeGraph({ nodes: epics, dependencies: [] }));

    expect(size(result.current.nodes, "g1")).toEqual({ width: NODE_WIDTH, height: NODE_HEIGHT });
    expect(result.current.nodes.some((n) => n.parentId)).toBe(false);

    await act(async () => FakeWorker.instances.at(-1)!.respond());

    expect(result.current.nodes.filter((n) => n.parentId === "g1")).toHaveLength(INLINE_LIMIT + 1);
  });
});
