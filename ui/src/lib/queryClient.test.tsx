import { useQueryClient } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { shepherdFetch } from "../api/client";
import { ShepherdError } from "../api/problem";
import { ToastProvider } from "../components/Toast";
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

  it("calls onAuthExpired when a query fails with 401", async () => {
    const onAuthExpired = vi.fn();
    const client = createQueryClient({ onAuthExpired });

    await client
      .getQueryCache()
      .build(client, {
        queryKey: ["session"],
        queryFn: () => Promise.reject(shepherd(401)),
        retry: false,
      })
      .fetch()
      .catch(() => {});
    expect(onAuthExpired).toHaveBeenCalledTimes(1);
  });

  it("routes mutation 401 to onAuthExpired instead of the toast path", async () => {
    const onMutationError = vi.fn();
    const onAuthExpired = vi.fn();
    const client = createQueryClient({ onMutationError, onAuthExpired });

    await client
      .getMutationCache()
      .build(client, { mutationFn: () => Promise.reject(shepherd(401)) })
      .execute(undefined)
      .catch(() => {});
    expect(onAuthExpired).toHaveBeenCalledTimes(1);
    expect(onMutationError).not.toHaveBeenCalled();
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
