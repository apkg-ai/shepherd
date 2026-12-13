import { QueryClient, type QueryKey } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getGetBrowserSessionQueryKey } from "../api/generated/identity/identity";
import { getGetTaskQueryKey } from "../api/generated/tasks/tasks";
import { getListTaskTypesQueryKey } from "../api/generated/task-types/task-types";
import { FakeEventSource } from "../test/fakeEventSource";
import { makeEvent } from "../test/fixtures";
import { BATCH_MS, isProjectLive, subscribeProjectEvents, type StreamState } from "./events";

const P = crypto.randomUUID();
const task = crypto.randomUUID();
const taskKey = getGetTaskQueryKey(P, task);
const typesKey = getListTaskTypesQueryKey(P);
const sessionKey = getGetBrowserSessionQueryKey();

let queryClient: QueryClient;
let states: StreamState[];
let unsubscribe: () => void;

function subscribe() {
  unsubscribe = subscribeProjectEvents({
    projectId: P,
    queryClient,
    onState: (state) => states.push(state),
  });
  return FakeEventSource.latest();
}

/** Marks every seeded query fresh again, so the next invalidation is observable. */
function seed() {
  const keys: QueryKey[] = [taskKey, typesKey, sessionKey];
  for (const key of keys) queryClient.setQueryData(key, {});
}

const invalidated = (key: readonly unknown[]) => queryClient.getQueryState(key)?.isInvalidated;

const sessionEvent = () =>
  makeEvent({ type: "session.recorded", project_id: P, affected_ids: [task] });

beforeEach(() => {
  vi.useFakeTimers();
  FakeEventSource.autoOpen = false;
  queryClient = new QueryClient();
  states = [];
  seed();
});

afterEach(() => {
  unsubscribe();
  vi.useRealTimers();
});

describe("subscribeProjectEvents", () => {
  it("resyncs on a first open, since the feed starts at the current high water", () => {
    const source = subscribe();
    expect(source.url).toBe(`/api/v1/projects/${P}/events`);
    expect(isProjectLive(queryClient, P)).toBe(false);

    source.open();

    expect(states).toEqual(["live"]);
    expect(isProjectLive(queryClient, P)).toBe(true);
    expect(invalidated(taskKey)).toBe(true);
    expect(invalidated(sessionKey)).toBe(false);
  });

  it("batches the events of a short burst into one invalidation", () => {
    subscribe().open();
    seed();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");

    FakeEventSource.latest().change(sessionEvent());
    vi.advanceTimersByTime(BATCH_MS - 50);
    FakeEventSource.latest().change(makeEvent({ type: "task_type.changed", project_id: P }));
    vi.advanceTimersByTime(49);
    expect(invalidate).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1);
    expect(invalidate).toHaveBeenCalledTimes(1);
    expect(invalidated(taskKey)).toBe(true);
    expect(invalidated(typesKey)).toBe(true);
  });

  it.each([
    ["is not an event", "{not json"],
    ["breaks the contract", JSON.stringify({ ...sessionEvent(), affected_ids: ["t1"] })],
    [
      "belongs to another project",
      JSON.stringify(makeEvent({ type: "task_type.changed", project_id: crypto.randomUUID() })),
    ],
  ])("resyncs instead of trusting a frame that %s", (_, data) => {
    subscribe().open();
    seed();

    FakeEventSource.latest().send("change", data, "9");

    expect(invalidated(taskKey)).toBe(true);
    expect(invalidated(typesKey)).toBe(true);
  });

  it("replays from the last event id after a drop, without a resync", () => {
    const first = subscribe();
    first.open();
    first.change({ ...sessionEvent(), id: "7" });
    vi.advanceTimersByTime(BATCH_MS);
    seed();

    first.fail();

    expect(first.closed).toBe(true);
    expect(states).toEqual(["live", "reconnecting"]);
    expect(isProjectLive(queryClient, P)).toBe(false);
    // An expired session refuses the stream too; the probe surfaces it.
    expect(invalidated(sessionKey)).toBe(true);
    expect(invalidated(typesKey)).toBe(false);

    vi.advanceTimersByTime(1_000);
    const second = FakeEventSource.latest();
    expect(second).not.toBe(first);
    expect(second.url).toBe(`/api/v1/projects/${P}/events?after=7`);

    second.open();
    expect(states.at(-1)).toBe("live");
    expect(invalidated(typesKey)).toBe(false);
  });

  it("resyncs a reconnect that has no cursor to resume from", () => {
    subscribe().fail();
    expect(states).toEqual(["reconnecting"]);

    vi.advanceTimersByTime(1_000);
    expect(FakeEventSource.latest().url).toBe(`/api/v1/projects/${P}/events`);
    FakeEventSource.latest().open();

    expect(invalidated(typesKey)).toBe(true);
  });

  it("resyncs and resumes at the cursor a resync_required frame names", () => {
    const first = subscribe();
    first.open();
    first.change(sessionEvent());
    seed();

    first.send("resync_required", JSON.stringify({ cursor: "42", reason: "cursor_expired" }));

    expect(first.closed).toBe(true);
    expect(invalidated(typesKey)).toBe(true);
    expect(FakeEventSource.latest().url).toBe(`/api/v1/projects/${P}/events?after=42`);
    // The pending batch was folded into the resync.
    seed();
    vi.advanceTimersByTime(BATCH_MS);
    expect(invalidated(taskKey)).toBe(false);
  });

  it("starts over at the high water when a resync_required frame has no usable cursor", () => {
    const first = subscribe();
    first.open();
    first.change({ ...sessionEvent(), id: "5" });

    first.send("resync_required", "{}");

    expect(FakeEventSource.latest().url).toBe(`/api/v1/projects/${P}/events`);
  });

  it("backs off up to 15 s between attempts and starts over after an open", () => {
    subscribe();
    const delays = [1_000, 2_000, 4_000, 8_000, 15_000, 15_000];
    for (const delay of delays) {
      const failed = FakeEventSource.latest();
      failed.fail();
      vi.advanceTimersByTime(delay - 1);
      expect(FakeEventSource.latest()).toBe(failed);
      vi.advanceTimersByTime(1);
      expect(FakeEventSource.latest()).not.toBe(failed);
    }

    FakeEventSource.latest().open();
    const failed = FakeEventSource.latest();
    failed.fail();
    vi.advanceTimersByTime(1_000);
    expect(FakeEventSource.latest()).not.toBe(failed);
  });

  it("stops everything on unsubscribe", () => {
    const source = subscribe();
    source.open();
    source.change(sessionEvent());
    seed();

    unsubscribe();
    vi.advanceTimersByTime(60_000);

    expect(source.closed).toBe(true);
    expect(isProjectLive(queryClient, P)).toBe(false);
    expect(invalidated(taskKey)).toBe(false);
    expect(FakeEventSource.instances).toHaveLength(1);
  });

  it("cancels a scheduled reconnect on unsubscribe", () => {
    subscribe().fail();

    unsubscribe();
    vi.advanceTimersByTime(60_000);

    expect(FakeEventSource.instances).toHaveLength(1);
  });
});
