import type { QueryClient } from "@tanstack/react-query";
import * as zod from "zod";
import { getGetBrowserSessionQueryKey } from "../api/generated/identity/identity";
import type { Event } from "../api/generated/model/event";
import { ListHistoryResponse } from "../api/generated/zod/history/history.zod";
import { invalidateForEvents, resyncProject } from "../api/invalidate";

export type StreamState = "connecting" | "live" | "reconnecting";

export const BATCH_MS = 200;
export const BACKOFF_MS = [1_000, 2_000, 4_000, 8_000, 15_000];

const eventSchema = ListHistoryResponse.shape.items.element;
const resyncSchema = zod.object({ cursor: zod.string().regex(/^\d+$/), reason: zod.string() });
const CURSOR = /^\d+$/;

const live = new WeakMap<QueryClient, Set<string>>();

/** Whether a project's feed is connected: its cached queries then stay fresh until an event says otherwise. */
export function isProjectLive(queryClient: QueryClient, projectId: string): boolean {
  return live.get(queryClient)?.has(projectId) ?? false;
}

function parse(data: unknown): unknown {
  try {
    return JSON.parse(String(data));
  } catch {
    return undefined;
  }
}

interface StreamOptions {
  projectId: string;
  queryClient: QueryClient;
  onState: (state: StreamState) => void;
  createEventSource?: (url: string) => EventSource;
}

/**
 * Follows one project's change feed (plan/08): batches events into cache invalidations, resumes
 * from the last event id after a drop, and resynchronizes whenever events may have been missed.
 * Returns the unsubscribe function.
 */
export function subscribeProjectEvents(options: StreamOptions): () => void {
  const { projectId, queryClient, onState } = options;
  const createEventSource = options.createEventSource ?? ((url) => new EventSource(url));
  const liveProjects = live.get(queryClient) ?? new Set<string>();
  live.set(queryClient, liveProjects);

  let source: EventSource | undefined;
  let cursor: string | undefined;
  let pending: Event[] = [];
  let flushTimer: ReturnType<typeof setTimeout> | undefined;
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  let failures = 0;

  const setState = (state: StreamState) => {
    if (state === "live") liveProjects.add(projectId);
    else liveProjects.delete(projectId);
    onState(state);
  };

  const flush = () => {
    flushTimer = undefined;
    const batch = pending;
    pending = [];
    void invalidateForEvents(queryClient, projectId, batch);
  };

  const resync = () => {
    clearTimeout(flushTimer);
    flushTimer = undefined;
    pending = [];
    void resyncProject(queryClient, projectId);
  };

  const connect = () => {
    const resuming = cursor !== undefined;
    const url = `/api/v1/projects/${encodeURIComponent(projectId)}/events`;
    const stream = createEventSource(resuming ? `${url}?after=${cursor}` : url);
    source = stream;

    stream.onopen = () => {
      failures = 0;
      setState("live");
      // Without a cursor the server starts at its current high water: anything before is unknown.
      if (!resuming) resync();
    };

    stream.addEventListener("change", (message) => {
      if (CURSOR.test(message.lastEventId)) cursor = message.lastEventId;
      const event = eventSchema.safeParse(parse(message.data));
      if (!event.success || event.data.project_id !== projectId) {
        resync();
        return;
      }
      pending.push(event.data);
      flushTimer ??= setTimeout(flush, BATCH_MS);
    });

    stream.addEventListener("resync_required", (message) => {
      const signal = resyncSchema.safeParse(parse(message.data));
      stream.close();
      cursor = signal.success ? signal.data.cursor : undefined;
      resync();
      connect();
    });

    // Network drops and HTTP refusals both land here; one reconnect path covers them.
    stream.onerror = () => {
      stream.close();
      source = undefined;
      setState("reconnecting");
      // An expired session refuses the stream too: the session probe surfaces sign-in.
      void queryClient.invalidateQueries({ queryKey: getGetBrowserSessionQueryKey() });
      retryTimer = setTimeout(connect, BACKOFF_MS[Math.min(failures, BACKOFF_MS.length - 1)]);
      failures++;
    };
  };

  connect();

  return () => {
    clearTimeout(flushTimer);
    clearTimeout(retryTimer);
    const stream = source;
    source = undefined;
    stream?.close();
    liveProjects.delete(projectId);
  };
}
