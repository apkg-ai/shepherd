import { getListClaimsQueryKey, listClaims } from "../../../api/generated/claims/claims";
import { getListEpicsQueryKey, listEpics } from "../../../api/generated/epics/epics";
import { getListTasksQueryKey, listTasks } from "../../../api/generated/tasks/tasks";
import { MAX_PAGE, useAllGoals, useAllPages, useAllTaskTypes } from "../../../lib/paging";
import type { TaskRow } from "./filterTasks";

export interface EpicOption {
  id: string;
  label: string;
}

export interface TypeOption {
  key: string;
  label: string;
}

export interface TaskList {
  status: "pending" | "error" | "ready";
  error?: unknown;
  retry: () => void;
  rows: TaskRow[];
  epics: EpicOption[];
  types: TypeOption[];
}

const EMPTY: TaskList = { status: "pending", retry: () => {}, rows: [], epics: [], types: [] };

/** Every task with its epic, goal, type label and active claim; claims never block the list. */
export function useTaskList(projectId: string): TaskList {
  const tasks = useAllPages(getListTasksQueryKey(projectId), (cursor, signal) =>
    listTasks(projectId, { cursor, limit: MAX_PAGE }, { signal }),
  );
  const epics = useAllPages(getListEpicsQueryKey(projectId), (cursor, signal) =>
    listEpics(projectId, { cursor, limit: MAX_PAGE }, { signal }),
  );
  const goals = useAllGoals(projectId);
  const types = useAllTaskTypes(projectId);
  const claims = useAllPages(getListClaimsQueryKey(projectId, { active: true }), (cursor, signal) =>
    listClaims(projectId, { active: true, cursor, limit: MAX_PAGE }, { signal }),
  );

  const sources = [tasks, epics, goals, types];
  const failed = sources.filter((source) => source.isError);
  const retry = () => {
    for (const source of failed) void source.refetch();
  };

  if (failed.length > 0) {
    return { ...EMPTY, status: "error", error: failed[0]?.error, retry };
  }
  if (sources.some((source) => source.isPending)) {
    return { ...EMPTY, retry };
  }

  const goalById = new Map((goals.data ?? []).map((goal) => [goal.id, goal]));
  const epicById = new Map((epics.data ?? []).map((epic) => [epic.id, epic]));
  const typeByKey = new Map((types.data ?? []).map((type) => [type.key, type]));
  const claimByTask = new Map((claims.data ?? []).map((claim) => [claim.task_id, claim]));

  const rows: TaskRow[] = (tasks.data ?? []).map((task) => {
    const epic = epicById.get(task.epic_id);
    const goal = epic ? goalById.get(epic.goal_id) : undefined;
    const claim = claimByTask.get(task.id);
    return {
      task,
      ...(epic ? { epicTitle: epic.title } : {}),
      ...(goal ? { goalTitle: goal.title } : {}),
      typeLabel: typeByKey.get(task.type_key)?.label ?? task.type_key,
      ...(claim ? { claim } : {}),
    };
  });
  rows.sort((a, b) => Date.parse(b.task.updated_at) - Date.parse(a.task.updated_at));

  // An epic whose goal is not loaded (archived) sorts after the rest, by title.
  const sortedEpics = [...(epics.data ?? [])].sort((a, b) => {
    const goalA = goalById.get(a.goal_id)?.title;
    const goalB = goalById.get(b.goal_id)?.title;
    if (goalA === undefined && goalB === undefined) return a.title.localeCompare(b.title);
    if (goalA === undefined) return 1;
    if (goalB === undefined) return -1;
    return goalA.localeCompare(goalB) || a.title.localeCompare(b.title);
  });

  return {
    status: "ready",
    retry,
    rows,
    epics: sortedEpics.map((epic) => {
      const goal = goalById.get(epic.goal_id);
      return { id: epic.id, label: goal ? `${goal.title} › ${epic.title}` : epic.title };
    }),
    types: (types.data ?? []).map((type) => ({ key: type.key, label: type.label })),
  };
}
