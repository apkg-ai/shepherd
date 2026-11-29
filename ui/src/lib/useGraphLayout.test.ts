import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { layoutPositions, type LayoutBox, type LayoutEdge } from "./dagreLayout";
import { FakeWorker } from "../test/fakeWorker";

const chain = (count: number) => ({
  boxes: Array.from({ length: count }, (_, i): LayoutBox => ({
    id: `n${i}`,
    width: 280,
    height: 60,
  })),
  edges: Array.from({ length: count - 1 }, (_, i): LayoutEdge => ({
    source: `n${i}`,
    target: `n${i + 1}`,
  })),
});

async function loadHook() {
  vi.resetModules();
  return import("./useGraphLayout");
}

function render(
  useGraphLayout: Awaited<ReturnType<typeof loadHook>>["useGraphLayout"],
  graph: ReturnType<typeof chain>,
  scope = "task:e1",
) {
  return renderHook((props) => useGraphLayout(props.scope, props.boxes, props.edges), {
    initialProps: { scope, ...graph },
  });
}

beforeEach(() => {
  FakeWorker.instances = [];
  vi.stubGlobal("Worker", FakeWorker);
});

afterEach(() => vi.unstubAllGlobals());

describe("useGraphLayout", () => {
  it("lays out a small graph inline without a worker", async () => {
    const { useGraphLayout, INLINE_LIMIT } = await loadHook();
    const graph = chain(INLINE_LIMIT);
    const { result } = render(useGraphLayout, graph);

    expect(result.current).toEqual(layoutPositions(graph.boxes, graph.edges));
    expect(FakeWorker.instances).toHaveLength(0);
  });

  it("lays out a large graph in a module worker, once per topology", async () => {
    const { useGraphLayout, INLINE_LIMIT } = await loadHook();
    const graph = chain(INLINE_LIMIT + 1);
    const { result } = render(useGraphLayout, graph);
    render(useGraphLayout, graph, "task:other-view-of-the-same-graph");

    expect(result.current).toBeUndefined();
    const [worker] = FakeWorker.instances;
    expect(FakeWorker.instances).toHaveLength(1);
    expect(worker!.options).toEqual({ type: "module" });
    expect(worker!.url.pathname).toMatch(/dagreLayout\.worker\.ts$/);
    expect(worker!.posted).toHaveLength(1);

    await act(async () => worker!.respond());

    expect(result.current).toEqual(layoutPositions(graph.boxes, graph.edges));
  });

  it("reuses a scope's layout on a revisit", async () => {
    const { useGraphLayout, INLINE_LIMIT } = await loadHook();
    const graph = chain(INLINE_LIMIT + 1);
    const first = render(useGraphLayout, graph);
    await act(async () => FakeWorker.instances[0]!.respond());
    first.unmount();

    const { result } = render(useGraphLayout, graph);

    expect(result.current).toBeDefined();
    expect(FakeWorker.instances[0]!.posted).toHaveLength(0);
  });

  it("keeps the previous positions while a changed topology lays out", async () => {
    const { useGraphLayout, INLINE_LIMIT } = await loadHook();
    const before = chain(INLINE_LIMIT + 1);
    const { result, rerender } = render(useGraphLayout, before);
    const worker = FakeWorker.instances[0]!;
    await act(async () => worker.respond());
    const previous = result.current;

    const after = chain(INLINE_LIMIT + 2);
    rerender({ scope: "task:e1", ...after });

    expect(result.current).toBe(previous);
    await act(async () => worker.respond());
    expect(result.current).toEqual(layoutPositions(after.boxes, after.edges));
  });

  it("falls back to an inline layout when the worker fails", async () => {
    const { useGraphLayout, INLINE_LIMIT } = await loadHook();
    const graph = chain(INLINE_LIMIT + 1);
    const { result, rerender } = render(useGraphLayout, graph);
    const worker = FakeWorker.instances[0]!;

    await act(async () => worker.fail());

    expect(worker.terminated).toBe(true);
    expect(result.current).toEqual(layoutPositions(graph.boxes, graph.edges));
    const larger = chain(INLINE_LIMIT + 2);
    rerender({ scope: "task:e1", ...larger });
    expect(result.current).toEqual(layoutPositions(larger.boxes, larger.edges));
    expect(FakeWorker.instances).toHaveLength(1);
  });
});
