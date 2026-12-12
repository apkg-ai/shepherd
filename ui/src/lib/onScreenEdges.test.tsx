import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  ReactFlowProvider,
  useReactFlowStoreApi,
  type Edge,
  type InternalNode,
  type NodesStore,
} from "@xyflow/react";
import { DAG_START_ID } from "./graphLayout";
import { EDGE_CULL_LIMIT, onScreenNodeIds, useOnScreenEdges } from "./onScreenEdges";

const internal = (id: string, x: number, y: number) =>
  [id, { id, internals: { positionAbsolute: { x, y } }, measured: { width: 100, height: 50 } }] as [
    string,
    InternalNode,
  ];

// A 1000 × 500 view at zoom 2, panned so flow x 100..600 and y 0..250 are visible.
const view = (nodes: Array<[string, InternalNode]>) => ({
  nodeLookup: new Map(nodes) as NodesStore["nodeLookup"],
  transform: [-200, 0, 2] as [number, number, number],
  width: 1000,
  height: 500,
});

describe("onScreenNodeIds", () => {
  it("lists real nodes overlapping the view and skips the synthetic hubs", () => {
    const ids = onScreenNodeIds(
      view([
        internal("left-edge", 20, 0),
        internal("inside", 300, 100),
        internal("off-right", 601, 0),
        internal("below", 300, 251),
        internal(DAG_START_ID, 300, 0),
      ]),
    );
    expect(ids.split(" ")).toEqual(["left-edge", "inside"]);
  });
});

describe("useOnScreenEdges", () => {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ReactFlowProvider>{children}</ReactFlowProvider>
  );
  const edge = (id: string, source: string, target: string): Edge => ({ id, source, target });

  it("passes a small graph's edges through untouched", () => {
    const edges = [edge("e1", "a", "b")];
    const { result } = renderHook(() => useOnScreenEdges(edges), { wrapper });
    expect(result.current).toBe(edges);
  });

  it("keeps only edges touching an on-screen node above the cull limit", () => {
    const filler = Array.from({ length: EDGE_CULL_LIMIT }, (_, i) =>
      edge(`far${i}`, "far-a", "far-b"),
    );
    const edges = [edge("in", "inside", "far-a"), edge("hub", DAG_START_ID, "far-b"), ...filler];
    const { result } = renderHook(
      () => ({ edges: useOnScreenEdges(edges), stores: useReactFlowStoreApi() }),
      { wrapper },
    );
    expect(result.current.edges).toEqual([]);

    const { nodeLookup, ...viewport } = view([
      internal("inside", 300, 100),
      internal("far-a", 5000, 0),
      internal("far-b", 5000, 900),
      internal(DAG_START_ID, 300, 0),
    ]);
    act(() => {
      result.current.stores.nodesStore.setState({ nodeLookup });
      result.current.stores.viewportStore.setState(viewport);
    });

    expect(result.current.edges.map((e) => e.id)).toEqual(["in"]);
  });

  it("recounts when React Flow moves a node in place under a still view", () => {
    const filler = Array.from({ length: EDGE_CULL_LIMIT }, (_, i) =>
      edge(`far${i}`, "far-a", "far-b"),
    );
    const edges = [edge("in", "mover", "far-a"), ...filler];
    const { result } = renderHook(
      () => ({ edges: useOnScreenEdges(edges), stores: useReactFlowStoreApi() }),
      { wrapper },
    );
    const { nodeLookup, ...viewport } = view([
      internal("mover", 5000, 0),
      internal("far-a", 5000, 0),
      internal("far-b", 5000, 900),
    ]);
    act(() => {
      result.current.stores.nodesStore.setState({ nodeLookup });
      result.current.stores.viewportStore.setState(viewport);
    });
    expect(result.current.edges).toEqual([]);

    // Same Map, same view: only the node store notifies, as React Flow's setNodes does.
    act(() => {
      nodeLookup.set(...internal("mover", 300, 100));
      result.current.stores.nodesStore.setState({});
    });

    expect(result.current.edges.map((e) => e.id)).toEqual(["in"]);
  });
});
