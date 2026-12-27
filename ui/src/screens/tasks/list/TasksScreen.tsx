import { useDeferredValue, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useParams, useSearchParams } from "react-router";
import { ListTodo, SearchX } from "lucide-react";
import { useGetProject } from "../../../api/generated/projects/projects";
import type { TaskPhase } from "../../../api/generated/model/taskPhase";
import { Breadcrumbs } from "../../../components/Breadcrumbs";
import { Button } from "../../../components/Button";
import { FilterBar } from "../../../components/FilterBar";
import { FilterSelect } from "../../../components/FilterSelect";
import { PageHeader } from "../../../components/PageHeader";
import { Segmented, type SegmentedOption } from "../../../components/Segmented";
import { STATUS_FILTERS, StatusFilter, type FilterValue } from "../../../components/StatusFilter";
import { EmptyState, ErrorState, LoadingState } from "../../../components/states";
import inputStyles from "../../../components/Input.module.css";
import { useSearchParam, useSearchText } from "../../../lib/useSearchParam";
import { PHASE_LABEL_KEYS } from "../../../lib/phaseLabels";
import { facetCounts, matches, TASK_PHASES, type TaskFilters } from "./filterTasks";
import { TaskTable } from "./TaskTable";
import { useTaskList } from "./useTaskList";
import styles from "./TasksScreen.module.css";

const PHASE_FILTERS: readonly (TaskPhase | "all")[] = ["all", ...TASK_PHASES];
const FILTER_PARAMS = ["q", "status", "phase", "type", "epic"];

export function TasksScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  const list = useTaskList(projectId!);
  const [urlText, setUrlText] = useSearchText("q");
  const [status, setStatus] = useSearchParam<FilterValue>("status", STATUS_FILTERS, "active");
  const [phase, setPhase] = useSearchParam<TaskPhase | "all">("phase", PHASE_FILTERS, "all");
  const [type, setType] = useSearchParam(
    "type",
    ["all", ...list.types.map((option) => option.key)],
    "all",
  );
  const [epic, setEpic] = useSearchParam(
    "epic",
    ["all", ...list.epics.map((option) => option.id)],
    "all",
  );
  const [, setSearchParams] = useSearchParams();

  // Local text, because the URL lags a render behind and would revert a keystroke.
  const [text, setText] = useState(urlText);
  const lastWritten = useRef(urlText);
  useEffect(() => {
    if (urlText !== lastWritten.current) {
      lastWritten.current = urlText;
      setText(urlText);
    }
  }, [urlText]);
  const deferredText = useDeferredValue(text);

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  const filters: TaskFilters = { q: deferredText, status, phase, type, epic };
  const matching = list.rows.filter((row) => matches(row, filters));
  const facets = facetCounts(list.rows, filters);
  const ready = list.status === "ready";
  const filtersActive =
    filters.q !== "" || status !== "active" || phase !== "all" || type !== "all" || epic !== "all";

  const onSearchChange = (value: string) => {
    lastWritten.current = value;
    setText(value);
    setUrlText(value);
  };

  const clearFilters = () => {
    setSearchParams(
      (prev) => {
        const params = new URLSearchParams(prev);
        for (const name of FILTER_PARAMS) params.delete(name);
        return params;
      },
      { replace: true },
    );
  };

  const phaseOptions: SegmentedOption<TaskPhase | "all">[] = [
    { value: "all", label: t("task.list.phaseAll"), count: facets.phase.all },
    ...TASK_PHASES.map((value) => ({
      value,
      label: t(PHASE_LABEL_KEYS[value]),
      count: facets.phase[value],
    })),
  ];

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: t("task.list.title") },
        ]}
      />
      <PageHeader title={t("task.list.title")} description={t("task.list.description")} />
      {ready ? (
        <>
          <FilterBar>
            <input
              type="search"
              className={`${inputStyles.input} ${styles.search}`}
              aria-label={t("task.list.search")}
              placeholder={t("task.list.searchPlaceholder")}
              value={text}
              onChange={(event) => onSearchChange(event.target.value)}
            />
            <StatusFilter
              label={t("task.list.status")}
              showLabel
              value={status}
              onChange={setStatus}
              counts={{
                active: facets.status.active,
                done: facets.status.done,
                total: facets.status.all,
              }}
            />
            <Segmented
              label={t("task.list.phase")}
              showLabel
              options={phaseOptions}
              value={phase}
              onChange={setPhase}
            />
            <FilterSelect
              label={t("task.list.type")}
              value={type}
              options={[
                { value: "all", label: t("task.list.typeAll") },
                ...list.types.map((option) => ({ value: option.key, label: option.label })),
              ]}
              onChange={setType}
            />
            <FilterSelect
              label={t("task.list.epic")}
              value={epic}
              options={[
                { value: "all", label: t("task.list.epicAll") },
                ...list.epics.map((option) => ({ value: option.id, label: option.label })),
              ]}
              onChange={setEpic}
            />
          </FilterBar>
          <div className={styles.summary}>
            <p role="status">
              {t("task.list.showing", { matching: matching.length, total: list.rows.length })}
            </p>
            {filtersActive && matching.length > 0 ? (
              <Button onClick={clearFilters}>{t("task.list.clear")}</Button>
            ) : null}
          </div>
        </>
      ) : null}
      {list.status === "pending" ? (
        <LoadingState />
      ) : list.status === "error" ? (
        <ErrorState error={list.error} onRetry={list.retry} />
      ) : list.rows.length === 0 ? (
        <EmptyState title={t("task.list.emptyTitle")} icon={<ListTodo />}>
          <p>{t("task.list.emptyText")}</p>
        </EmptyState>
      ) : matching.length === 0 ? (
        <EmptyState title={t("task.list.noMatch")} icon={<SearchX />}>
          <Button onClick={clearFilters}>{t("task.list.clear")}</Button>
        </EmptyState>
      ) : (
        <TaskTable key={JSON.stringify(filters)} projectId={projectId!} rows={matching} />
      )}
    </>
  );
}
