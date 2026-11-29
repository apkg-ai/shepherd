import { graphlib, layout } from "@dagrejs/dagre";

export interface LayoutBox {
  id: string;
  width: number;
  height: number;
}

export interface LayoutEdge {
  source: string;
  target: string;
}

export type Positions = ReadonlyMap<string, { x: number; y: number }>;

// Crossing-minimisation sweeps grow superlinearly: about 0.35 s at 500 nodes, 4 s at 2,000.
export const ORDER_SWEEP_LIMIT = 500;

/** Top-to-bottom Dagre layout; Dagre places centers, React Flow wants top-left corners. */
export function layoutPositions(boxes: LayoutBox[], edges: LayoutEdge[]): Positions {
  const g = new graphlib.Graph();
  g.setGraph({ rankdir: "TB", nodesep: 40, ranksep: 60 });
  g.setDefaultEdgeLabel(() => ({}));
  for (const box of boxes) g.setNode(box.id, { width: box.width, height: box.height });
  for (const edge of edges) g.setEdge(edge.source, edge.target);
  layout(g, { disableOptimalOrderHeuristic: boxes.length > ORDER_SWEEP_LIMIT });

  return new Map(
    boxes.map((box) => {
      const center = g.node(box.id) as { x: number; y: number };
      return [box.id, { x: center.x - box.width / 2, y: center.y - box.height / 2 }];
    }),
  );
}

/** Identifies a layout: the same boxes and edges in any order give the same key. */
export function layoutKey(boxes: LayoutBox[], edges: LayoutEdge[]): string {
  const ids = boxes.map((b) => `${b.id}:${b.width}x${b.height}`).toSorted();
  const links = edges.map((e) => `${e.source}>${e.target}`).toSorted();
  return `${ids.join(",")}|${links.join(",")}`;
}
