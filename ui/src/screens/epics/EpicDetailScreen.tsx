import { lazy, Suspense } from "react";
import { ClipboardList } from "lucide-react";
import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { useGetGoal } from "../../api/generated/goals/goals";
import { useGetEpic, useGetEpicGraph } from "../../api/generated/epics/epics";
import { useListTasksInfinite } from "../../api/generated/tasks/tasks";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { Card } from "../../components/CardGrid";
import { EligibilityPanel } from "../../components/EligibilityPanel";
import { FilteredCards } from "../../components/FilteredCards";
import { LinkButton } from "../../components/LinkButton";
import { PageHeader } from "../../components/PageHeader";
import { PhaseBadge } from "../../components/PhaseBadge";
import { ProgressCounts } from "../../components/ProgressCounts";
import { StatusBadge } from "../../components/StatusBadge";
import badgeStyles from "../../components/StatusBadge.module.css";
import { STATUS_FILTERS } from "../../components/StatusFilter";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { DocumentsSection } from "../documents/DocumentsSection";
import { Timeline } from "../history/Timeline";
import { cursorPaging, loadedItems, useAllTaskTypesIncludingArchived } from "../../lib/paging";
import { isClosed } from "../../lib/status";
import { useSearchParam } from "../../lib/useSearchParam";
import { EpicLearnings } from "./EpicLearnings";
import styles from "./EpicDetailScreen.module.css";

// Lazy so the React Flow + dagre stack loads only when a graph actually renders.
const GraphScreen = lazy(() =>
  import("../graph/GraphScreen").then((m) => ({ default: m.GraphScreen })),
);

export function EpicDetailScreen() {
  const { t } = useTranslation();
  const { projectId, epicId } = useParams<{ projectId: string; epicId: string }>();
  const project = useGetProject(projectId!);
  const epic = useGetEpic(projectId!, epicId!);
  const goal = useGetGoal(projectId!, epic.data?.goal_id ?? "", {
    query: { enabled: Boolean(epic.data?.goal_id) },
  });
  const tasks = useListTasksInfinite(projectId!, { epic_id: epicId! }, { query: cursorPaging });
  // The graph includes archived tasks, which the default list omits.
  const graphQuery = useGetEpicGraph(projectId!, epicId!);
  const taskTypes = useAllTaskTypesIncludingArchived(projectId!);
  const runsLast = new Set(
    (taskTypes.data ?? []).filter((type) => type.runs_last).map((type) => type.key),
  );
  const [filter, setFilter] = useSearchParam("status", STATUS_FILTERS, "active");

  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (epic.isLoadingError) {
    return <ErrorState error={epic.error} onRetry={() => void epic.refetch()} />;
  }
  if (project.isPending || epic.isPending || goal.isPending || tasks.isPending) {
    return <LoadingState />;
  }
  if (goal.isLoadingError) {
    return <ErrorState error={goal.error} onRetry={() => void goal.refetch()} />;
  }
  if (tasks.isLoadingError) {
    return <ErrorState error={tasks.error} onRetry={() => void tasks.refetch()} />;
  }

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: goal.data.title, to: `/projects/${projectId}/goals/${epic.data.goal_id}` },
          { label: epic.data.title },
        ]}
      />

      <PageHeader
        title={epic.data.title}
        actions={
          <>
            <LinkButton to={`/projects/${projectId}/epics/${epicId}/tasks/new`} variant="primary">
              {t("epic.detail.newTask")}
            </LinkButton>
            <LinkButton to={`/projects/${projectId}/epics/${epicId}/edit`}>
              {t("epic.detail.edit")}
            </LinkButton>
          </>
        }
      >
        <div className={styles.meta}>
          <StatusBadge status={epic.data.status} />
          {epic.data.task_counts.total > 0 ? (
            <ProgressCounts counts={epic.data.task_counts} unit="task" />
          ) : null}
        </div>
      </PageHeader>

      <div className={styles.eligibility}>
        <EligibilityPanel kind="epic" eligibility={epic.data.eligibility} projectId={projectId!} />
      </div>

      {graphQuery.isSuccess && graphQuery.data.nodes.length === 0 ? (
        <EmptyState title={t("epic.detail.emptyTasksTitle")} icon={<ClipboardList />}>
          <p className={styles.emptyHint}>{t("epic.detail.emptyTasksCta")}</p>
        </EmptyState>
      ) : (
        <Suspense fallback={<LoadingState />}>
          <GraphScreen
            projectId={projectId!}
            level="task"
            scopeId={epicId!}
            graphQuery={graphQuery}
            detailPath={(nodeId) => `/projects/${projectId}/tasks/${nodeId}`}
            listContent={
              <FilteredCards
                items={loadedItems(tasks.data)}
                isDone={isClosed}
                filter={filter}
                onFilterChange={setFilter}
                paging={tasks}
                renderCard={(task) => (
                  <Card
                    key={task.id}
                    to={`/projects/${projectId}/tasks/${task.id}`}
                    title={task.title}
                    status={task.status}
                    tags={
                      <>
                        <StatusBadge status={task.status} />
                        <PhaseBadge phase={task.phase} />
                        {runsLast.has(task.type_key) ? (
                          <span className={badgeStyles.badge}>{t("task.type.runsLast")}</span>
                        ) : null}
                      </>
                    }
                    meta={task.type_key}
                  />
                )}
              />
            }
          />
        </Suspense>
      )}

      <EpicLearnings
        projectId={projectId!}
        epicId={epicId!}
        memory={project.data.settings.memory}
        taskTitles={new Map(loadedItems(tasks.data).map((task) => [task.id, task.title]))}
      />

      <DocumentsSection
        projectId={projectId!}
        ownerKind="epic"
        ownerId={epicId!}
        heading={t("document.section.title")}
      />

      <Timeline projectId={projectId!} resourceId={epicId!} />
    </>
  );
}
