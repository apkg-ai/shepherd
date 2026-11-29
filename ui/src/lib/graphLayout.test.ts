import { describe, expect, it } from "vitest";
import { MarkerType } from "@xyflow/react";
import {
  addDagEndpoints,
  dependencyEdge,
  graphNode,
  layoutNodes,
  placeEdges,
  placeNodes,
} from "./graphLayout";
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

describe("placeNodes and placeEdges", () => {
  it("leave out what the layout has not placed yet", () => {
    const positions = new Map([["a", { x: 1, y: 2 }]]);
    const nodes = [graphNode(node("a")), graphNode(node("b"))];
    const edges = [dependencyEdge(dep("d1", "a", "b"))];

    expect(placeNodes(nodes, positions)).toEqual([{ ...nodes[0], position: { x: 1, y: 2 } }]);
    expect(placeEdges(edges, positions)).toEqual([]);
    expect(placeEdges(edges, new Map([...positions, ["b", { x: 0, y: 0 }]]))).toEqual(edges);
  });
});

describe("node frames", () => {
  it("declare size and centred handles so React Flow need not measure", () => {
    const { nodes } = addDagEndpoints([graphNode(node("a"))], []);
    for (const n of nodes) {
      expect(n.measured).toEqual({ width: n.width, height: n.height });
      expect(n.handles).toEqual([
        expect.objectContaining({ type: "target", position: "top", x: (n.width! - 10) / 2, y: -5 }),
        expect.objectContaining({ type: "source", position: "bottom", y: n.height! - 5 }),
      ]);
    }
    expect(nodes.map((n) => [n.width, n.height])).toEqual([
      [124, 54],
      [280, 66],
      [124, 54],
    ]);
  });
});
