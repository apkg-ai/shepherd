import { describe, expect, it } from "vitest";
import type { Task } from "../../../api/generated/model/task";
import { makeTask } from "../../../test/fixtures";
import { facetCounts, matches, TASK_PHASES, type TaskFilters, type TaskRow } from "./filterTasks";

const defaults: TaskFilters = { q: "", status: "all", phase: "all", type: "all", epic: "all" };

function makeRow(task: Partial<Task> = {}, extra: Partial<TaskRow> = {}): TaskRow {
  return { task: makeTask(task), typeLabel: "Code", ...extra };
}

describe("matches", () => {
  it("matches the title and the description case-insensitively", () => {
    const byTitle = makeRow({ title: "Write the Parser", description: "" });
    const byDescription = makeRow({ title: "Other", description: "Handles the parser input" });
    expect(matches(byTitle, { ...defaults, q: "parser" })).toBe(true);
    expect(matches(byTitle, { ...defaults, q: "PARSER" })).toBe(true);
    expect(matches(byDescription, { ...defaults, q: "parser" })).toBe(true);
    expect(matches(byDescription, { ...defaults, q: "missing" })).toBe(false);
  });

  it("ignores surrounding spaces and treats an empty query as matching everything", () => {
    const row = makeRow({ title: "Write the parser" });
    expect(matches(row, { ...defaults, q: "  parser  " })).toBe(true);
    expect(matches(row, { ...defaults, q: "" })).toBe(true);
    expect(matches(row, { ...defaults, q: "   " })).toBe(true);
  });

  it("filters by status alone", () => {
    const open = makeRow({ status: "open" });
    const done = makeRow({ status: "done" });
    const cancelled = makeRow({ status: "cancelled" });
    expect(matches(open, { ...defaults, status: "active" })).toBe(true);
    expect(matches(done, { ...defaults, status: "active" })).toBe(false);
    expect(matches(cancelled, { ...defaults, status: "active" })).toBe(false);
    expect(matches(done, { ...defaults, status: "done" })).toBe(true);
    expect(matches(cancelled, { ...defaults, status: "done" })).toBe(true);
    expect(matches(open, { ...defaults, status: "done" })).toBe(false);
    expect(matches(done, { ...defaults, status: "all" })).toBe(true);
  });

  it("filters by phase, type and epic alone", () => {
    const row = makeRow({ phase: "work_review", type_key: "code", epic_id: "e1" });
    expect(matches(row, { ...defaults, phase: "work_review" })).toBe(true);
    expect(matches(row, { ...defaults, phase: "planning" })).toBe(false);
    expect(matches(row, { ...defaults, type: "code" })).toBe(true);
    expect(matches(row, { ...defaults, type: "research" })).toBe(false);
    expect(matches(row, { ...defaults, epic: "e1" })).toBe(true);
    expect(matches(row, { ...defaults, epic: "e2" })).toBe(false);
  });

  it("combines every filter", () => {
    const row = makeRow({
      title: "Write the parser",
      status: "open",
      phase: "execution",
      type_key: "code",
      epic_id: "e1",
    });
    const f: TaskFilters = {
      q: "parser",
      status: "active",
      phase: "execution",
      type: "code",
      epic: "e1",
    };
    expect(matches(row, f)).toBe(true);
    expect(matches(row, { ...f, q: "other" })).toBe(false);
    expect(matches(row, { ...f, status: "done" })).toBe(false);
    expect(matches(row, { ...f, phase: "planning" })).toBe(false);
    expect(matches(row, { ...f, type: "research" })).toBe(false);
    expect(matches(row, { ...f, epic: "e2" })).toBe(false);
  });
});

describe("facetCounts", () => {
  const rows = [
    makeRow({
      title: "Alpha parser",
      status: "open",
      phase: "planning",
      type_key: "code",
      epic_id: "e1",
    }),
    makeRow({
      title: "Beta parser",
      status: "open",
      phase: "execution",
      type_key: "code",
      epic_id: "e1",
    }),
    makeRow({
      title: "Gamma",
      status: "open",
      phase: "execution",
      type_key: "research",
      epic_id: "e2",
    }),
    makeRow({
      title: "Delta parser",
      status: "done",
      phase: "complete",
      type_key: "code",
      epic_id: "e2",
    }),
  ];

  it("counts each phase under every other filter, ignoring the phase filter itself", () => {
    const f: TaskFilters = {
      q: "parser",
      status: "active",
      phase: "execution",
      type: "all",
      epic: "all",
    };
    const counts = facetCounts(rows, f);
    // q=parser and status=active keep Alpha and Beta; the phase filter is ignored.
    expect(counts.phase).toEqual({
      all: 2,
      planning: 1,
      plan_review: 0,
      execution: 1,
      work_review: 0,
      complete: 0,
    });
  });

  it("counts each status under every other filter, ignoring the status filter itself", () => {
    const f: TaskFilters = { q: "parser", status: "done", phase: "all", type: "code", epic: "all" };
    const counts = facetCounts(rows, f);
    // q=parser and type=code keep Alpha, Beta and Delta; the status filter is ignored.
    expect(counts.status).toEqual({ active: 2, done: 1, all: 3 });
  });

  it("applies the epic filter to both count sets", () => {
    const counts = facetCounts(rows, { ...defaults, epic: "e2" });
    expect(counts.status).toEqual({ active: 1, done: 1, all: 2 });
    expect(counts.phase.all).toBe(2);
    expect(counts.phase.execution).toBe(1);
    expect(counts.phase.complete).toBe(1);
  });

  it("covers every generated phase", () => {
    const counts = facetCounts(rows, defaults);
    expect(Object.keys(counts.phase).sort()).toEqual(["all", ...TASK_PHASES].sort());
  });
});
