import { QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { createQueryClient } from "../../lib/queryClient";
import { makeSubmission } from "../../test/fixtures";
import { server, submissionListHandler } from "../../test/msw";
import { useReviewQueue } from "./useReviewQueue";

const minutesAgo = (n: number) => new Date(Date.now() - n * 60_000).toISOString();

function makeWrapper() {
  const client = createQueryClient();
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

describe("useReviewQueue", () => {
  it("caps a very long queue at its oldest submissions", async () => {
    // Newest first, as the API lists them: q0 is the newest, q1000 the oldest.
    const many = Array.from({ length: 1001 }, (_, i) =>
      makeSubmission({ id: `q${i}`, task_id: "t1", kind: "work", created_at: minutesAgo(i) }),
    );
    server.use(submissionListHandler(many, 200));

    const { result } = renderHook(() => useReviewQueue("p1", "human"), {
      wrapper: makeWrapper(),
    });

    await waitFor(() => expect(result.current.status).toBe("ready"));
    expect(result.current.capped).toBe(true);
    expect(result.current.tabs.work).toHaveLength(1000);
    expect(result.current.tabs.work[0]?.id).toBe("q1000");
    expect(result.current.tabs.work.at(-1)?.id).toBe("q1");
  });
});
