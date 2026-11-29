import { layoutPositions, type LayoutBox, type LayoutEdge } from "./dagreLayout";

export interface LayoutRequest {
  id: number;
  boxes: LayoutBox[];
  edges: LayoutEdge[];
}

self.addEventListener("message", (event: MessageEvent<LayoutRequest>) => {
  const { id, boxes, edges } = event.data;
  self.postMessage({ id, positions: layoutPositions(boxes, edges) });
});
