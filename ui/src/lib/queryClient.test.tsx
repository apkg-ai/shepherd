import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { shepherdFetch } from "../api/client";
import { ShepherdError } from "../api/problem";
import { getGetBrowserSessionQueryKey } from "../api/generated/identity/identity";
import { getGetProjectQueryKey, getListProjectsQueryKey } from "../api/generated/projects/projects";
import { ToastProvider } from "../components/Toast";
import { FakeEventSource } from "../test/fakeEventSource";
import { makeBrowserSession } from "../test/fixtures";
import { subscribeProjectEvents } from "./events";
import { AppQueryProvider, createQueryClient } from "./queryClient";

function shepherd(status: number, type = "test-error"): ShepherdError {
  return new ShepherdError({
    type: `urn:shepherd:error:${type}`,
    title: "Test",
    status,
  });
}

describe("createQueryClient", () => {
  it("leaves retries to the transport: a network failure costs exactly four fetches", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const fetch = vi.spyOn(globalThis, "fetch").mockRejectedValue(new TypeError("network down"));
    try {
      const client = createQueryClient();
      await expect(
        client.fetchQuery({
          queryKey: ["unreachable"],
          queryFn: () => shepherdFetch("/api/v1/unreachable", { method: "GET" }),
        }),
      ).rejects.toThrow(TypeError);
      expect(fetch).toHaveBeenCalledTimes(4);
    } finally {
      fetch.mockRestore();
      vi.useRealTimers();
    }
  });

  it("reports mutation errors unless the mutation opts out", async () => {
    const onError = vi.fn();
    const client = createQueryClient({ onMutationError: onError });

    await client
      .getMutationCache()
      .build(client, {
        mutationFn: () => Promise.reject(shepherd(409)),
      })
      .execute(undefined)
      .catch(() => {});
    expect(onError).toHaveBeenCalledWith("Test");

    onError.mockClear();
    await client
      .getMutationCache()
      .build(client, {
        mutationFn: () => Promise.reject(shepherd(422)),
        meta: { silent: true },
      })
      .execute(undefined)
      .catch(() => {});
    expect(onError).not.toHaveBeenCalled();

    await client
      .getMutationCache()
      .build(client, {
        mutationFn: () => Promise.reject(new Error("plain failure")),
      })
      .execute(undefined)
      .catch(() => {});
    expect(onError).toHaveBeenCalledWith("Request failed");
  });

  function withSession() {
    const onMutationError = vi.fn();
    const client = createQueryClient({ onMutationError });
    client.setQueryData(getGetBrowserSessionQueryKey(), makeBrowserSession());
    const sessionRechecked = () =>
      client.getQueryState(getGetBrowserSessionQueryKey())?.isInvalidated;
    return { client, onMutationError, sessionRechecked };
  }

  const failingQuery = (client: QueryClient, queryKey: readonly unknown[]) =>
    client
      .getQueryCache()
      .build(client, { queryKey, queryFn: () => Promise.reject(shepherd(401)), retry: false })
      .fetch()
      .catch(() => {});

  const failingMutation = (client: QueryClient, meta?: Record<string, unknown>) =>
    client
      .getMutationCache()
      .build(client, { mutationFn: () => Promise.reject(shepherd(401)), meta })
      .execute(undefined)
      .catch(() => {});

  it("re-reads the session when a query fails with 401", async () => {
    const { client, sessionRechecked } = withSession();
    await failingQuery(client, ["/api/v1/projects"]);
    expect(sessionRechecked()).toBe(true);
  });

  it("does not loop when the session read itself fails with 401", async () => {
    const { client } = withSession();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    await failingQuery(client, getGetBrowserSessionQueryKey());
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("routes a mutation 401 to a session re-read instead of the toast", async () => {
    const { client, onMutationError, sessionRechecked } = withSession();
    await failingMutation(client);
    expect(sessionRechecked()).toBe(true);
    expect(onMutationError).not.toHaveBeenCalled();
  });

  it("treats a 401 from signing in as a wrong token, not an ended session", async () => {
    const { client, onMutationError, sessionRechecked } = withSession();
    await failingMutation(client, { silent: true, signIn: true });
    expect(sessionRechecked()).toBe(false);
    expect(onMutationError).not.toHaveBeenCalled();
  });
});

describe("live project caching", () => {
  it("keeps a live project's queries fresh until its feed drops", async () => {
    vi.useFakeTimers();
    try {
      const client = createQueryClient();
      const P = crypto.randomUUID();
      const reads = { project: 0, registry: 0 };
      const read = (key: readonly unknown[], name: keyof typeof reads) =>
        client.fetchQuery({ queryKey: key, queryFn: () => ++reads[name] });
      FakeEventSource.autoOpen = false;
      const unsubscribe = subscribeProjectEvents({
        projectId: P,
        queryClient: client,
        onState() {},
      });
      FakeEventSource.latest().open();
      await read(getGetProjectQueryKey(P), "project");
      await read(getListProjectsQueryKey(), "registry");

      vi.advanceTimersByTime(60_000);
      await read(getGetProjectQueryKey(P), "project");
      await read(getListProjectsQueryKey(), "registry");
      expect(reads).toEqual({ project: 1, registry: 2 });

      FakeEventSource.latest().fail();
      await read(getGetProjectQueryKey(P), "project");
      expect(reads.project).toBe(2);
      unsubscribe();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("AppQueryProvider", () => {
  it("provides a query client wired to the toast stack", async () => {
    function Probe() {
      const client = useQueryClient();
      return <p>{client ? "has client" : "no client"}</p>;
    }
    render(
      <ToastProvider>
        <AppQueryProvider>
          <Probe />
        </AppQueryProvider>
      </ToastProvider>,
    );
    await waitFor(() => expect(screen.getByText("has client")).toBeInTheDocument());
  });
});
