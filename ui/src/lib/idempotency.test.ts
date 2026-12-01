import { renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { newIdempotencyKey, useIntentKeys } from "./idempotency";

describe("newIdempotencyKey", () => {
  it("returns a valid UUID", () => {
    const key = newIdempotencyKey();
    expect(key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
  });

  it("returns unique keys on each call", () => {
    const a = newIdempotencyKey();
    const b = newIdempotencyKey();
    expect(a).not.toBe(b);
  });
});

describe("useIntentKeys", () => {
  it("reuses an intent's key across retries and across renders", () => {
    const { result, rerender } = renderHook(() => useIntentKeys());
    const first = result.current.keyFor("blockTask");
    rerender();
    expect(result.current.keyFor("blockTask")).toBe(first);
  });

  it("keeps separate keys for separate intents", () => {
    const { result } = renderHook(() => useIntentKeys());
    expect(result.current.keyFor("blockTask")).not.toBe(result.current.keyFor("cancelTask"));
  });

  it("starts a new key once the intent completes", () => {
    const { result } = renderHook(() => useIntentKeys());
    const first = result.current.keyFor("renew");
    result.current.complete("renew");
    expect(result.current.keyFor("renew")).not.toBe(first);
  });
});
