import { lazy, Suspense } from "react";
import { Layers } from "lucide-react";
import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { useGetGoal, useGetGoalGraph } from "../../api/generated/goals/goals";
import { useListEpicsInfinite } from "../../api/generated/epics/epics";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { Card } from "../../components/CardGrid";
import { FilteredCards } from "../../components/FilteredCards";
import { LinkButton } from "../../components/LinkButton";
import { PageHeader } from "../../components/PageHeader";
import { ProgressCounts } from "../../components/ProgressCounts";
import { StatusBadge } from "../../components/StatusBadge";
import { STATUS_FILTERS } from "../../components/StatusFilter";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { isClosed } from "../../lib/status";
import { useSearchParam } from "../../lib/useSearchParam";
import styles from "./GoalDetailScreen.module.css";

// Lazy so the React Flow + dagre stack loads only when a graph actually renders.
const GraphScreen = lazy(() =>
  import("../graph/GraphScreen").then((m) => ({ default: m.GraphScreen })),
);

export function GoalDetailScreen() {
  const { t } = useTranslation();
  const { projectId, goalId } = useParams<{ projectId: string; goalId: string }>();
  const project = useGetProject(projectId!);
  const goal = useGetGoal(projectId!, goalId!);
  const epics = useListEpicsInfinite(projectId!, { goal_id: goalId! }, { query: cursorPaging });
  // The graph includes archived epics, which the default list omits.
  const graphQuery = useGetGoalGraph(projectId!, goalId!);
  const [filter, setFilter] = useSearchParam("status", STATUS_FILTERS, "active");

  if (project.isPending || goal.isPending || epics.isPending) {
    return <LoadingState />;
  }
  if (goal.isLoadingError) {
    return <ErrorState error={goal.error} onRetry={() => void goal.refetch()} />;
  }
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (epics.isLoadingError) {
    return <ErrorState error={epics.error} onRetry={() => void epics.refetch()} />;
  }

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: goal.data.title },
        ]}
      />

      <PageHeader
        title={goal.data.title}
        actions={
          <>
            <LinkButton to={`/projects/${projectId}/goals/${goalId}/epics/new`} variant="primary">
              {t("goal.detail.newEpic")}
            </LinkButton>
            <LinkButton to={`/projects/${projectId}/goals/${goalId}/edit`}>
              {t("goal.detail.edit")}
            </LinkButton>
          </>
        }
      >
        <div className={styles.meta}>
          {goal.data.completed ? <StatusBadge status="done" /> : null}
          {goal.data.epic_counts.total > 0 ? (
            <ProgressCounts counts={goal.data.epic_counts} unit="epic" />
          ) : null}
        </div>
      </PageHeader>

      {graphQuery.isSuccess && graphQuery.data.nodes.length === 0 ? (
        <EmptyState title={t("goal.detail.emptyEpicsTitle")} icon={<Layers />}>
          <p className={styles.emptyHint}>{t("goal.detail.emptyEpicsCta")}</p>
        </EmptyState>
      ) : (
        <Suspense fallback={<LoadingState />}>
          <GraphScreen
            projectId={projectId!}
            level="epic"
            scopeId={goalId!}
            graphQuery={graphQuery}
            detailPath={(nodeId) => `/projects/${projectId}/epics/${nodeId}`}
            listContent={
              <FilteredCards
                items={loadedItems(epics.data)}
                isDone={isClosed}
                filter={filter}
                onFilterChange={setFilter}
                paging={epics}
                renderCard={(epic) => (
                  <Card
                    key={epic.id}
                    to={`/projects/${projectId}/epics/${epic.id}`}
                    title={epic.title}
                    status={epic.status}
                    tags={
                      <>
                        <StatusBadge status={epic.status} />
                        {epic.task_counts.total > 0 ? (
                          <ProgressCounts counts={epic.task_counts} unit="task" />
                        ) : null}
                      </>
                    }
                    meta={
                      epic.task_counts.total > 0
                        ? t("goal.detail.taskCount", { count: epic.task_counts.total })
                        : undefined
                    }
                  />
                )}
              />
            }
          />
        </Suspense>
      )}
    </>
  );
}
