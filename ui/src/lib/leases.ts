import { createContext, useContext } from "react";

export interface Lease {
  claimId: string;
  token: string;
  phase: "plan" | "execute";
  expiresAt: string;
}

export interface LeaseStore {
  leases: ReadonlyMap<string, Lease>;
  hold: (taskId: string, lease: Lease) => void;
  drop: (taskId: string) => void;
}

export const LeaseContext = createContext<LeaseStore | null>(null);

/** The lease this browser holds on a task, if any. */
export function useLease(taskId: string) {
  const store = useContext(LeaseContext);
  if (!store) throw new Error("useLease needs a LeaseProvider");
  return {
    lease: store.leases.get(taskId),
    hold: (lease: Lease) => store.hold(taskId, lease),
    drop: () => store.drop(taskId),
  };
}
