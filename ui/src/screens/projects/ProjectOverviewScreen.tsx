import { lazy, Suspense, useState } from "react";
import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { ArchivedBadge } from "../../components/ArchivedBadge";
import { Card } from "../../components/CardGrid";
import { FilteredCards } from "../../components/FilteredCards";
import { LinkButton } from "../../components/LinkButton";
import { PageHeader } from "../../components/PageHeader";
import { ProgressCounts } from "../../components/ProgressCounts";
import { StatusBadge } from "../../components/StatusBadge";
import type { FilterValue } from "../../components/StatusFilter";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { useAllGoals } from "../../lib/paging";
import styles from "./ProjectOverviewScreen.module.css";

// Lazy so the React Flow + dagre stack loads only when a graph actually renders.
const ProjectGraphView = lazy(() =>
  import("../graph/ProjectGraphView").then((m) => ({ default: m.ProjectGraphView })),
);

export function ProjectOverviewScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  // Every goal: the graph draws each one and the header counts them.
  const goals = useAllGoals(projectId!);
  const [filter, setFilter] = useState<FilterValue>("active");

  if (project.isPending || goals.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (goals.isLoadingError) {
    return <ErrorState error={goals.error} onRetry={() => void goals.refetch()} />;
  }

  const allGoals = goals.data;

  return (
    <>
      <Breadcrumbs
        items={[{ label: t("common.nav.projects"), to: "/" }, { label: project.data.name }]}
      />
      <PageHeader
        title={
          <>
            {project.data.name}
            {project.data.archived ? (
              <>
                {" "}
                <ArchivedBadge />
              </>
            ) : null}
            {(allGoals.length > 0 || project.data.epic_counts.total > 0) && (
              <span className={styles.counts}>
                {t("project.overview.goalCount", { count: allGoals.length })}
                {project.data.epic_counts.total > 0 && (
                  <>
                    {" "}
                    · <ProgressCounts counts={project.data.epic_counts} />
                  </>
                )}
              </span>
            )}
          </>
        }
        description={project.data.description || undefined}
        actions={
          <>
            <LinkButton to={`/projects/${projectId}/review`}>
              {t("project.overview.review")}
            </LinkButton>
            <LinkButton to={`/projects/${projectId}/knowledge`}>
              {t("project.overview.knowledge")}
            </LinkButton>
            <LinkButton to={`/projects/${projectId}/history`}>
              {t("project.overview.history")}
            </LinkButton>
            <LinkButton to={`/projects/${projectId}/settings`}>
              {t("project.overview.settings")}
            </LinkButton>
            <LinkButton to={`/projects/${projectId}/goals/new`} variant="primary">
              {t("project.overview.newGoal")}
            </LinkButton>
          </>
        }
      />

      {allGoals.length === 0 ? (
        <EmptyState title={t("project.overview.emptyGoalsTitle")} icon="🎯">
          <LinkButton to={`/projects/${projectId}/goals/new`} variant="primary">
            {t("project.overview.emptyGoalsCta")}
          </LinkButton>
        </EmptyState>
      ) : (
        <Suspense fallback={<LoadingState />}>
          <ProjectGraphView
            projectId={projectId!}
            listContent={
              <FilteredCards
                items={allGoals}
                isDone={(goal) => goal.completed}
                filter={filter}
                onFilterChange={setFilter}
                renderCard={(goal) => (
                  <Card
                    key={goal.id}
                    to={`/projects/${projectId}/goals/${goal.id}`}
                    title={goal.title}
                    description={goal.description || undefined}
                    status={goal.completed ? "done" : undefined}
                    badge={goal.completed ? <StatusBadge status="done" /> : undefined}
                    meta={
                      goal.epic_counts.total > 0
                        ? t("project.overview.epicCount", { count: goal.epic_counts.total })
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
