import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useRecentDayKeys } from "./useRecentDayKeys";

describe("useRecentDayKeys", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 23, 23, 59));
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves to the next day at each local midnight", () => {
    const { result } = renderHook(() => useRecentDayKeys());
    expect(result.current).toEqual({ today: "2026-12-23", yesterday: "2026-12-22" });

    act(() => vi.advanceTimersByTime(60_000));
    expect(result.current).toEqual({ today: "2026-12-24", yesterday: "2026-12-23" });

    act(() => vi.advanceTimersByTime(24 * 60 * 60_000));
    expect(result.current).toEqual({ today: "2026-12-25", yesterday: "2026-12-24" });
  });

  it("clears its timer on unmount", () => {
    const { unmount } = renderHook(() => useRecentDayKeys());
    expect(vi.getTimerCount()).toBe(1);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
