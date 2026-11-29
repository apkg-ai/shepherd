import { useEffect, useMemo, useSyncExternalStore } from "react";
import {
  layoutKey,
  layoutPositions,
  type LayoutBox,
  type LayoutEdge,
  type Positions,
} from "./dagreLayout";
import type { LayoutRequest } from "./dagreLayout.worker";

// Up to here an inline layout costs tens of milliseconds, so small graphs never show a pending state.
export const INLINE_LIMIT = 100;
const MAX_CACHED_SCOPES = 20;

interface Layout {
  key: string;
  positions: Positions;
}

const cache = new Map<string, Layout>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

function remember(scope: string, entry: Layout) {
  cache.delete(scope);
  cache.set(scope, entry);
  if (cache.size > MAX_CACHED_SCOPES) cache.delete(cache.keys().next().value!);
  for (const listener of listeners) listener();
}

let worker: Worker | undefined;
let workerFailed = false;
let nextRequestId = 0;
const requests = new Map<number, { request: LayoutRequest; resolve: (p: Positions) => void }>();
const inflight = new Map<string, Promise<Positions>>();

function layoutWorker(): Worker {
  if (worker) return worker;
  worker = new Worker(new URL("./dagreLayout.worker.ts", import.meta.url), { type: "module" });
  worker.addEventListener(
    "message",
    (event: MessageEvent<{ id: number; positions: Positions }>) => {
      requests.get(event.data.id)?.resolve(event.data.positions);
      requests.delete(event.data.id);
    },
  );
  // A worker that cannot load must not leave the graph pending forever: lay out inline instead.
  worker.addEventListener("error", () => {
    workerFailed = true;
    worker?.terminate();
    for (const { request, resolve } of requests.values())
      resolve(layoutPositions(request.boxes, request.edges));
    requests.clear();
  });
  return worker;
}

function layoutOffThread(key: string, boxes: LayoutBox[], edges: LayoutEdge[]) {
  let pending = inflight.get(key);
  if (!pending) {
    const request = { id: nextRequestId++, boxes, edges };
    pending = new Promise<Positions>((resolve) => requests.set(request.id, { request, resolve }));
    inflight.set(key, pending);
    void pending.then(() => inflight.delete(key));
    layoutWorker().postMessage(request);
  }
  return pending;
}

/**
 * Positions for a scope's graph. Large graphs lay out in a worker: until the first layout lands this
 * returns undefined, and after a topology change it keeps the previous positions until the new ones arrive.
 */
export function useGraphLayout(
  scope: string,
  boxes: LayoutBox[],
  edges: LayoutEdge[],
): Positions | undefined {
  const key = useMemo(() => layoutKey(boxes, edges), [boxes, edges]);
  const offThread = boxes.length > INLINE_LIMIT && typeof Worker !== "undefined" && !workerFailed;
  const inline = useMemo(
    () => (offThread ? undefined : layoutPositions(boxes, edges)),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- relayout only when the topology changes
    [offThread, key],
  );
  const cached = useSyncExternalStore(subscribe, () => cache.get(scope));

  useEffect(() => {
    if (!offThread || cached?.key === key) return;
    void layoutOffThread(key, boxes, edges).then((positions) =>
      remember(scope, { key, positions }),
    );
  }, [offThread, scope, key, boxes, edges, cached]);

  return inline ?? cached?.positions;
}
