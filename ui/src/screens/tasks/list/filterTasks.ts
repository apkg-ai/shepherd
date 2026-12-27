import type { Claim } from "../../../api/generated/model/claim";
import type { Task } from "../../../api/generated/model/task";
import { TaskPhase } from "../../../api/generated/model/taskPhase";
import type { FilterValue } from "../../../components/StatusFilter";
import { isClosed } from "../../../lib/status";

export const TASK_PHASES = Object.values(TaskPhase);

export interface TaskRow {
  task: Task;
  epicTitle?: string;
  goalTitle?: string;
  typeLabel: string;
  claim?: Claim;
}

export interface TaskFilters {
  q: string;
  status: FilterValue;
  phase: TaskPhase | "all";
  /** A type key, or "" for any type: "all" is a valid custom key. */
  type: string;
  /** "all" or an epic id. */
  epic: string;
}

/** Every filter but `skip` must match; facet counts skip their own filter. */
export function matches(row: TaskRow, f: TaskFilters, skip?: keyof TaskFilters): boolean {
  if (skip !== "q") {
    const q = f.q.trim().toLowerCase();
    if (
      q !== "" &&
      !row.task.title.toLowerCase().includes(q) &&
      !row.task.description.toLowerCase().includes(q)
    ) {
      return false;
    }
  }
  if (skip !== "status" && f.status !== "all" && isClosed(row.task) !== (f.status === "done")) {
    return false;
  }
  if (skip !== "phase" && f.phase !== "all" && row.task.phase !== f.phase) return false;
  if (skip !== "type" && f.type !== "" && row.task.type_key !== f.type) return false;
  if (skip !== "epic" && f.epic !== "all" && row.task.epic_id !== f.epic) return false;
  return true;
}

/** What each filter option would show if clicked: every other filter still applies. */
export function facetCounts(
  rows: TaskRow[],
  f: TaskFilters,
): { status: Record<FilterValue, number>; phase: Record<TaskPhase | "all", number> } {
  const statusBase = rows.filter((row) => matches(row, f, "status"));
  const phaseBase = rows.filter((row) => matches(row, f, "phase"));
  const phase: Record<TaskPhase | "all", number> = {
    all: phaseBase.length,
    planning: 0,
    plan_review: 0,
    execution: 0,
    work_review: 0,
    complete: 0,
  };
  for (const row of phaseBase) phase[row.task.phase] += 1;
  return {
    status: {
      active: statusBase.filter((row) => !isClosed(row.task)).length,
      done: statusBase.filter((row) => isClosed(row.task)).length,
      all: statusBase.length,
    },
    phase,
  };
}
