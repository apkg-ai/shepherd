import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { ChevronDown, ChevronRight, Layers, ListTodo, Target } from "lucide-react";
import { useListEpicsInfinite } from "../../api/generated/epics/epics";
import { useListTasksInfinite } from "../../api/generated/tasks/tasks";
import type { Goal } from "../../api/generated/model/goal";
import type { Epic } from "../../api/generated/model/epic";
import { LoadMore } from "../../components/LoadMore";
import { StatusBadge } from "../../components/StatusBadge";
import { PhaseBadge } from "../../components/PhaseBadge";
import { ProgressCounts } from "../../components/ProgressCounts";
import { LoadingState } from "../../components/states";
import { cursorPaging, loadedItems, useAllGoals } from "../../lib/paging";
import { isClosed } from "../../lib/status";
import styles from "./TabsView.module.css";

interface TabsViewProps {
  projectId: string;
  hideCompleted: boolean;
}

export function TabsView({ projectId, hideCompleted }: TabsViewProps) {
  const { t } = useTranslation();
  const { data, isLoading, isLoadingError } = useAllGoals(projectId);

  if (isLoading) return <LoadingState />;
  if (isLoadingError) return <div role="alert">{t("tabs.view.error")}</div>;

  const goals = (data ?? []).filter((g) => !hideCompleted || !g.completed);
  if (goals.length === 0 && hideCompleted) {
    return <p className={styles.allHidden}>{t("tabs.view.allHidden")}</p>;
  }

  return (
    <div role="group" aria-label={t("tabs.view.label")}>
      {goals.map((goal) => (
        <GoalRow key={goal.id} goal={goal} projectId={projectId} hideCompleted={hideCompleted} />
      ))}
    </div>
  );
}

function GoalRow({
  goal,
  projectId,
  hideCompleted,
}: {
  goal: Goal;
  projectId: string;
  hideCompleted: boolean;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const label = expanded ? t("tabs.view.collapseGoal") : t("tabs.view.expandGoal");

  return (
    <>
      <div
        className={`${styles.goalRow}${goal.completed ? ` ${styles.completed}` : ""}`}
        data-status={goal.completed ? "done" : "open"}
      >
        <button
          type="button"
          className={styles.toggle}
          onClick={() => setExpanded(!expanded)}
          aria-expanded={expanded}
          aria-label={label}
        >
          {expanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
        </button>
        <span className={styles.title}>
          <Link className={styles.titleLink} to={`/projects/${projectId}/goals/${goal.id}`}>
            <Target size={14} /> {goal.title}
          </Link>
        </span>
        <span className={styles.meta}>
          {goal.completed && <StatusBadge status="done" />}
          {goal.epic_counts.total > 0 && <ProgressCounts counts={goal.epic_counts} unit="epic" />}
        </span>
      </div>
      {expanded && (
        <EpicList projectId={projectId} goalId={goal.id} hideCompleted={hideCompleted} />
      )}
    </>
  );
}

function EpicList({
  projectId,
  goalId,
  hideCompleted,
}: {
  projectId: string;
  goalId: string;
  hideCompleted: boolean;
}) {
  const { t } = useTranslation();
  const epicsQuery = useListEpicsInfinite(projectId, { goal_id: goalId }, { query: cursorPaging });

  if (epicsQuery.isLoading) {
    return <div className={styles.loadingEpic}>{t("tabs.view.loading")}</div>;
  }
  if (epicsQuery.isLoadingError) {
    return <div role="alert">{t("tabs.view.error")}</div>;
  }

  const epics = loadedItems(epicsQuery.data).filter((e) => !hideCompleted || !isClosed(e));

  return (
    <>
      {epics.map((epic) => (
        <EpicRow key={epic.id} epic={epic} projectId={projectId} hideCompleted={hideCompleted} />
      ))}
      <LoadMore
        hasNextPage={epicsQuery.hasNextPage}
        isFetchingNextPage={epicsQuery.isFetchingNextPage}
        onLoadMore={() => void epicsQuery.fetchNextPage()}
      />
    </>
  );
}

function EpicRow({
  epic,
  projectId,
  hideCompleted,
}: {
  epic: Epic;
  projectId: string;
  hideCompleted: boolean;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const isDone = isClosed(epic);
  const label = expanded ? t("tabs.view.collapseEpic") : t("tabs.view.expandEpic");

  return (
    <>
      <div
        className={`${styles.epicRow}${isDone ? ` ${styles.completed}` : ""}`}
        data-status={epic.status}
      >
        <button
          type="button"
          className={styles.toggle}
          onClick={() => setExpanded(!expanded)}
          aria-expanded={expanded}
          aria-label={label}
        >
          {expanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
        </button>
        <span className={styles.title}>
          <Link className={styles.titleLink} to={`/projects/${projectId}/epics/${epic.id}`}>
            <Layers size={14} /> {epic.title}
          </Link>
        </span>
        <span className={styles.meta}>
          <StatusBadge status={epic.status} />
          {epic.task_counts.total > 0 && <ProgressCounts counts={epic.task_counts} unit="task" />}
        </span>
      </div>
      {expanded && (
        <TaskList projectId={projectId} epicId={epic.id} hideCompleted={hideCompleted} />
      )}
    </>
  );
}

function TaskList({
  projectId,
  epicId,
  hideCompleted,
}: {
  projectId: string;
  epicId: string;
  hideCompleted: boolean;
}) {
  const { t } = useTranslation();
  const tasksQuery = useListTasksInfinite(projectId, { epic_id: epicId }, { query: cursorPaging });

  if (tasksQuery.isLoading) {
    return <div className={styles.loadingTask}>{t("tabs.view.loading")}</div>;
  }
  if (tasksQuery.isLoadingError) {
    return <div role="alert">{t("tabs.view.error")}</div>;
  }

  const tasks = loadedItems(tasksQuery.data).filter((tk) => !hideCompleted || !isClosed(tk));

  return (
    <>
      {tasks.map((task) => {
        const isDone = isClosed(task);
        return (
          <div
            key={task.id}

            className={`${styles.taskRow}${isDone ? ` ${styles.completed}` : ""}`}
            data-status={task.status}
          >
            <span className={styles.title}>
              <Link className={styles.titleLink} to={`/projects/${projectId}/tasks/${task.id}`}>
                <ListTodo size={14} /> {task.title}
              </Link>
            </span>
            <span className={styles.meta}>
              <StatusBadge status={task.status} />
              <PhaseBadge phase={task.phase} />
              <span className={styles.typeKey}>{task.type_key}</span>
            </span>
          </div>
        );
      })}
      <LoadMore
        hasNextPage={tasksQuery.hasNextPage}
        isFetchingNextPage={tasksQuery.isFetchingNextPage}
        onLoadMore={() => void tasksQuery.fetchNextPage()}
      />
    </>
  );
}
