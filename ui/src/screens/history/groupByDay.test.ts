import { describe, expect, it } from "vitest";
import { makeEvent } from "../../test/fixtures";
import { groupByDay } from "./groupByDay";

const at = (day: number, hour: number) => new Date(2026, 11, day, hour).toISOString();

describe("groupByDay", () => {
  it("groups two local days newest first, keeping order inside a group", () => {
    const oldest = makeEvent({ type: "task.changed", project_id: "p1", occurred_at: at(22, 9) });
    const middle = makeEvent({ type: "task.changed", project_id: "p1", occurred_at: at(23, 8) });
    const newest = makeEvent({ type: "task.changed", project_id: "p1", occurred_at: at(23, 11) });

    const groups = groupByDay([newest, middle, oldest]);

    expect(groups.map((group) => group.key)).toEqual(["2026-12-23", "2026-12-22"]);
    expect(groups[0]!.events).toEqual([newest, middle]);
    expect(groups[1]!.events).toEqual([oldest]);
  });

  it("returns no group for no event", () => {
    expect(groupByDay([])).toEqual([]);
  });
});
