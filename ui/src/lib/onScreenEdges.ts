import { useCallback, useMemo, useSyncExternalStore } from "react";
import {
  useReactFlowStoreApi,
  type Edge,
  type NodesStore,
  type ViewportStore,
} from "@xyflow/react";
import { DAG_END_ID, DAG_START_ID } from "./graphLayout";

// React Flow keeps every edge whose bounding box crosses the view; on a wide graph that is nearly all.
export const EDGE_CULL_LIMIT = 500;

type ViewState = Pick<NodesStore, "nodeLookup"> &
  Pick<ViewportStore, "transform" | "width" | "height">;

/** Ids of the real nodes inside the view, joined so the store selector compares cheaply. */
export function onScreenNodeIds({ nodeLookup, transform, width, height }: ViewState): string {
  const [tx, ty, zoom] = transform;
  const left = -tx / zoom;
  const top = -ty / zoom;
  const right = left + width / zoom;
  const bottom = top + height / zoom;
  const ids: string[] = [];
  for (const node of nodeLookup.values()) {
    if (node.id === DAG_START_ID || node.id === DAG_END_ID) continue;
    const { x, y } = node.internals.positionAbsolute;
    const inside =
      x <= right &&
      y <= bottom &&
      x + (node.measured.width ?? 0) >= left &&
      y + (node.measured.height ?? 0) >= top;
    if (inside) ids.push(node.id);
  }
  return ids.join(" ");
}

/** Above the cull limit, only edges with a real endpoint on screen; synthetic hubs do not count. */
export function useOnScreenEdges<E extends Edge>(edges: E[]): E[] {
  const cull = edges.length > EDGE_CULL_LIMIT;
  const { nodesStore, viewportStore } = useReactFlowStoreApi();
  // React Flow updates nodeLookup in place, so recompute on every notice from either store.
  const subscribe = useCallback(
    (notify: () => void) => {
      const stopNodes = nodesStore.subscribe(notify);
      const stopViewport = viewportStore.subscribe(notify);
      return () => {
        stopNodes();
        stopViewport();
      };
    },
    [nodesStore, viewportStore],
  );
  const onScreen = useSyncExternalStore(
    subscribe,
    useCallback(
      () =>
        cull
          ? onScreenNodeIds({
              ...viewportStore.getState(),
              nodeLookup: nodesStore.getState().nodeLookup,
            })
          : "",
      [cull, nodesStore, viewportStore],
    ),
  );
  return useMemo(() => {
    if (!cull) return edges;
    const ids = new Set(onScreen.split(" "));
    return edges.filter((e) => ids.has(e.source) || ids.has(e.target));
  }, [cull, edges, onScreen]);
}
