import { describe, expect, it } from "vitest";
import { MarkerType } from "@xyflow/react";
import { dependencyEdge, graphNode, layoutNodes, topologyKey } from "./graphLayout";
import type { GraphNodesItem } from "../api/generated/model/graphNodesItem";
import type { Dependency } from "../api/generated/model/dependency";

const node = (id: string, title = "Node"): GraphNodesItem => ({
  id,
  title,
  status: "open",
  eligibility: {
    can_plan: true,
    can_execute: false,
    can_review: false,
    reasons: [],
    allowed_actions: [],
  },
  counts: { total: 0, done: 0, cancelled: 0, waived: 0 },
});

const dep = (id: string, prerequisite_id: string, dependent_id: string): Dependency => ({
  id,
  revision: 1,
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
  project_id: "proj-1",
  level: "epic",
  dependent_id,
  prerequisite_id,
});

describe("layoutNodes", () => {
  const layOut = (nodes: GraphNodesItem[], deps: Dependency[]) =>
    layoutNodes(nodes.map(graphNode), deps.map(dependencyEdge));

  it("returns no nodes for zero nodes", () => {
    expect(layOut([], [])).toEqual([]);
  });

  it("lays prerequisites above their dependents", () => {
    const laid = layOut([node("a"), node("b")], [dep("d1", "a", "b")]);
    const prerequisite = laid.find((n) => n.id === "a")!;
    const dependent = laid.find((n) => n.id === "b")!;
    expect(prerequisite.position.y).toBeLessThan(dependent.position.y);
  });

  it("places disconnected nodes at finite positions", () => {
    const laid = layOut([node("a"), node("b"), node("c")], []);
    expect(laid).toHaveLength(3);
    for (const n of laid) {
      expect(Number.isFinite(n.position.x)).toBe(true);
      expect(Number.isFinite(n.position.y)).toBe(true);
    }
  });

  it("passes node data through", () => {
    const data = layOut([node("a", "Alpha")], [])[0].data as GraphNodesItem;
    expect(data.id).toBe("a");
    expect(data.title).toBe("Alpha");
  });
});

describe("dependencyEdge", () => {
  it("carries the dependency's id, endpoints, revision and an arrowhead", () => {
    const edge = dependencyEdge({ ...dep("d1", "a", "b"), revision: 4 });
    expect(edge).toMatchObject({ id: "d1", source: "a", target: "b" });
    expect(edge.markerEnd).toEqual({ type: MarkerType.ArrowClosed });
    expect((edge.data as unknown as Dependency).revision).toBe(4);
  });
});

describe("topologyKey", () => {
  it("is stable regardless of input order", () => {
    const nodes = [node("b"), node("a"), node("c")];
    const deps = [dep("d2", "b", "c"), dep("d1", "a", "b")];

    const nodesReordered = [node("c"), node("a"), node("b")];
    const depsReordered = [dep("d1", "a", "b"), dep("d2", "b", "c")];

    expect(topologyKey(nodes, deps)).toBe(topologyKey(nodesReordered, depsReordered));
  });

  it("differs when node added", () => {
    const base = topologyKey([node("a"), node("b")], []);
    const extended = topologyKey([node("a"), node("b"), node("c")], []);
    expect(base).not.toBe(extended);
  });

  it("differs when dependency added", () => {
    const nodes = [node("a"), node("b")];
    const base = topologyKey(nodes, []);
    const extended = topologyKey(nodes, [dep("d1", "a", "b")]);
    expect(base).not.toBe(extended);
  });

  it("is same when only status changes", () => {
    const openNodes = [node("a"), node("b")];
    const doneNodes: GraphNodesItem[] = [
      { ...node("a"), status: "done" },
      { ...node("b"), status: "done" },
    ];
    const deps = [dep("d1", "a", "b")];
    expect(topologyKey(openNodes, deps)).toBe(topologyKey(doneNodes, deps));
  });
});
