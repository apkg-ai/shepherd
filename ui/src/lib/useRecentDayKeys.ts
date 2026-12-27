import { useEffect, useState } from "react";
import { recentDayKeys } from "./format";

/** Today's and yesterday's dayKey, re-rendering at each local midnight. */
export function useRecentDayKeys(): { today: string; yesterday: string } {
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const now = new Date();
    const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
    const timer = setTimeout(
      () => setTick((count) => count + 1),
      midnight.getTime() - now.getTime(),
    );
    return () => clearTimeout(timer);
  }, [tick]);
  return recentDayKeys();
}
