import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import { invalidateList } from "./paging";

describe("invalidateList", () => {
  it("refreshes the plain, infinite and all-pages reads of a list", async () => {
    const client = new QueryClient();
    const keys = [
      ["/api/v1/projects"],
      ["infinite", "/api/v1/projects"],
      ["/api/v1/projects/p1/goals", "all"],
    ];
    for (const key of keys) client.setQueryData(key, {});

    await invalidateList(client, ["/api/v1/projects"]);
    await invalidateList(client, ["/api/v1/projects/p1/goals"]);

    for (const key of keys) {
      expect(client.getQueryState(key)?.isInvalidated, JSON.stringify(key)).toBe(true);
    }
  });
});
