import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { LeaseProvider } from "../components/LeaseProvider";
import { useLease } from "./leases";

const lease = {
  claimId: "c1",
  token: "tok",
  phase: "plan" as const,
  expiresAt: "2026-11-29T10:00:00Z",
};

describe("useLease", () => {
  it("needs a LeaseProvider", () => {
    expect(() => renderHook(() => useLease("t1"))).toThrow("useLease needs a LeaseProvider");
  });

  it("holds and drops a lease per task", () => {
    const { result } = renderHook(() => ({ a: useLease("t1"), b: useLease("t2") }), {
      wrapper: LeaseProvider,
    });

    act(() => result.current.a.hold(lease));
    expect(result.current.a.lease).toEqual(lease);
    expect(result.current.b.lease).toBeUndefined();

    act(() => result.current.a.drop());
    expect(result.current.a.lease).toBeUndefined();
  });
});
