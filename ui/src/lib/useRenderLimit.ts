import { useState } from "react";

export const RENDER_STEP = 200;

/** Renders the first RENDER_STEP items, then RENDER_STEP more per showMore. */
export function useRenderLimit<T>(items: readonly T[]): {
  visible: T[];
  remaining: number;
  showMore: () => void;
} {
  const [limit, setLimit] = useState(RENDER_STEP);
  const visible = items.slice(0, limit);
  return {
    visible,
    remaining: items.length - visible.length,
    showMore: () => setLimit((value) => value + RENDER_STEP),
  };
}
