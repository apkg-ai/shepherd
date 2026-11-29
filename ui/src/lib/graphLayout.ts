import { MarkerType, Position } from "@xyflow/react";
import type { Node, Edge, NodeHandle } from "@xyflow/react";
import type { GraphNodesItem } from "../api/generated/model/graphNodesItem";
import type { Dependency } from "../api/generated/model/dependency";
import { layoutPositions, type LayoutBox, type Positions } from "./dagreLayout";

// Rendered sizes, CSS box plus border.
export const NODE_WIDTH = 280;
export const NODE_HEIGHT = 66;
const ENDPOINT_WIDTH = 124;
const ENDPOINT_HEIGHT = 54;
const HANDLE_SIZE = 10;

/**
 * A declared size and handles let React Flow skip mounting off-screen nodes just to measure them,
 * and keep nodes measured when their objects are rebuilt on every selection change.
 */
function frame(width: number, height: number) {
  const handle = (type: NodeHandle["type"], position: Position, y: number): NodeHandle => ({
    type,
    position,
    x: (width - HANDLE_SIZE) / 2,
    y,
    width: HANDLE_SIZE,
    height: HANDLE_SIZE,
  });
  return {
    width,
    height,
    measured: { width, height },
    handles: [
      handle("target", Position.Top, -HANDLE_SIZE / 2),
      handle("source", Position.Bottom, height - HANDLE_SIZE / 2),
    ],
  };
}

export function graphNode(item: GraphNodesItem): Node {
  return {
    id: item.id,
    type: "graphNode",
    position: { x: 0, y: 0 },
    data: item,
    ...frame(NODE_WIDTH, NODE_HEIGHT),
  };
}

export function dependencyEdge(dependency: Dependency): Edge {
  return {
    id: dependency.id,
    source: dependency.prerequisite_id,
    target: dependency.dependent_id,
    markerEnd: { type: MarkerType.ArrowClosed },
    data: dependency as unknown as Record<string, unknown>,
  };
}

export const DAG_START_ID = "__dag_start__";
export const DAG_END_ID = "__dag_end__";

export function addDagEndpoints(nodes: Node[], edges: Edge[]): { nodes: Node[]; edges: Edge[] } {
  if (nodes.length === 0) return { nodes, edges };

  const hasIncoming = new Set<string>();
  const hasOutgoing = new Set<string>();
  for (const e of edges) {
    hasIncoming.add(e.target);
    hasOutgoing.add(e.source);
  }

  const roots = nodes.filter((n) => !hasIncoming.has(n.id));
  const leaves = nodes.filter((n) => !hasOutgoing.has(n.id));

  const startNode: Node = {
    id: DAG_START_ID,
    type: "dagEndpoint",
    position: { x: 0, y: 0 },
    data: { label: "start" },
    ...frame(ENDPOINT_WIDTH, ENDPOINT_HEIGHT),
  };

  const endNode: Node = {
    id: DAG_END_ID,
    type: "dagEndpoint",
    position: { x: 0, y: 0 },
    data: { label: "end" },
    ...frame(ENDPOINT_WIDTH, ENDPOINT_HEIGHT),
  };

  const startEdges: Edge[] = roots.map((n) => ({
    id: `__start_${n.id}`,
    source: DAG_START_ID,
    target: n.id,
    markerEnd: { type: MarkerType.ArrowClosed },
  }));

  const endEdges: Edge[] = leaves.map((n) => ({
    id: `__end_${n.id}`,
    source: n.id,
    target: DAG_END_ID,
    markerEnd: { type: MarkerType.ArrowClosed },
  }));

  return {
    nodes: [startNode, ...nodes, endNode],
    edges: [...startEdges, ...edges, ...endEdges],
  };
}

const styleSize = (value: unknown, fallback: number) =>
  typeof value === "number" ? value : fallback;

/** A node's layout box: its declared frame, or the style size goal groups carry. */
export function layoutBox(n: Node): LayoutBox {
  return {
    id: n.id,
    width: n.width ?? styleSize(n.style?.width, NODE_WIDTH),
    height: n.height ?? styleSize(n.style?.height, NODE_HEIGHT),
  };
}

/** Nodes at their laid-out positions; a node the layout has not placed yet is left out. */
export function placeNodes(nodes: Node[], positions: Positions): Node[] {
  return nodes.flatMap((n) => {
    const position = positions.get(n.id);
    return position ? [{ ...n, position }] : [];
  });
}

/** Edges whose endpoints are both placed. */
export function placeEdges(edges: Edge[], positions: Positions): Edge[] {
  return edges.filter((e) => positions.has(e.source) && positions.has(e.target));
}

/** Inline layout for graphs that are always small. */
export function layoutNodes(nodes: Node[], edges: Pick<Edge, "source" | "target">[]): Node[] {
  return placeNodes(nodes, layoutPositions(nodes.map(layoutBox), edges));
}
