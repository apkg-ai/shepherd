import type { Event } from "../../api/generated/model/event";
import { dayKey } from "../../lib/format";

export interface DayGroup {
  key: string;
  events: Event[];
}

/** Consecutive events of one local day, keeping the feed's newest-first order. */
export function groupByDay(events: Event[]): DayGroup[] {
  const groups: DayGroup[] = [];
  for (const event of events) {
    const key = dayKey(event.occurred_at);
    const last = groups[groups.length - 1];
    if (last !== undefined && last.key === key) last.events.push(event);
    else groups.push({ key, events: [event] });
  }
  return groups;
}
