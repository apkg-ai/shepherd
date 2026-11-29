import { useMemo, useState, type ReactNode } from "react";
import { LeaseContext, type Lease, type LeaseStore } from "../lib/leases";

// Tokens live in memory only (plan/06): a reload forgets them and the claim lapses by TTL.
export function LeaseProvider({ children }: { children: ReactNode }) {
  const [leases, setLeases] = useState<ReadonlyMap<string, Lease>>(() => new Map());
  const store = useMemo<LeaseStore>(
    () => ({
      leases,
      hold: (taskId, lease) => setLeases((prev) => new Map(prev).set(taskId, lease)),
      drop: (taskId) =>
        setLeases((prev) => {
          const next = new Map(prev);
          next.delete(taskId);
          return next;
        }),
    }),
    [leases],
  );
  return <LeaseContext value={store}>{children}</LeaseContext>;
}
