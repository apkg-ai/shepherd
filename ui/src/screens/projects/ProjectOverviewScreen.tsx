import { lazy, Suspense } from "react";
import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { Target } from "lucide-react";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { ArchivedBadge } from "../../components/ArchivedBadge";
import { Card } from "../../components/CardGrid";
import { FilteredCards } from "../../components/FilteredCards";
import { LinkButton } from "../../components/LinkButton";
import { PageHeader } from "../../components/PageHeader";
import { ProgressCounts } from "../../components/ProgressCounts";
import { Segmented } from "../../components/Segmented";
import { StatusBadge } from "../../components/StatusBadge";
import { STATUS_FILTERS } from "../../components/StatusFilter";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { useAllGoals } from "../../lib/paging";
import { useSearchParam } from "../../lib/useSearchParam";
import { TabsView } from "../graph/TabsView";
import { NeedsAttention } from "./NeedsAttention";
import styles from "./ProjectOverviewScreen.module.css";
import viewBarStyles from "../../components/ViewBar.module.css";

// Lazy so the React Flow + dagre stack loads only when the graph view is chosen.
const ProjectGraphView = lazy(() =>
  import("../graph/ProjectGraphView").then((m) => ({ default: m.ProjectGraphView })),
);

const VIEWS = ["tree", "graph", "cards"] as const;
type View = (typeof VIEWS)[number];

export function ProjectOverviewScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  // Every goal: the graph draws each one and the header counts them.
  const goals = useAllGoals(projectId!);
  const [filter, setFilter] = useSearchParam("status", STATUS_FILTERS, "active");
  const [view, setView] = useSearchParam<View>("view", VIEWS, "tree");
  const [completed, setCompleted] = useSearchParam("completed", ["show", "hide"], "show");

  if (project.isPending || goals.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (goals.isLoadingError) {
    return <ErrorState error={goals.error} onRetry={() => void goals.refetch()} />;
  }

  const allGoals = goals.data;
  const hideCompleted = completed === "hide";

  const cards = (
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
  );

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
                    · <ProgressCounts counts={project.data.epic_counts} unit="epic" />
                  </>
                )}
              </span>
            )}
          </>
        }
        description={project.data.description || undefined}
        actions={
          <LinkButton to={`/projects/${projectId}/goals/new`} variant="primary">
            {t("project.overview.newGoal")}
          </LinkButton>
        }
      />

      <NeedsAttention projectId={projectId!} />

      {allGoals.length === 0 ? (
        <EmptyState title={t("project.overview.emptyGoalsTitle")} icon={<Target />}>
          <LinkButton to={`/projects/${projectId}/goals/new`} variant="primary">
            {t("project.overview.emptyGoalsCta")}
          </LinkButton>
        </EmptyState>
      ) : (
        <>
          <div className={viewBarStyles.viewBar}>
            <Segmented
              label={t("common.view.label")}
              showLabel
              options={VIEWS.map((value) => ({ value, label: t(`common.view.${value}`) }))}
              value={view}
              onChange={setView}
            />
            {view !== "cards" ? (
              <label>
                <input
                  type="checkbox"
                  checked={hideCompleted}
                  onChange={(event) => setCompleted(event.target.checked ? "hide" : "show")}
                />{" "}
                {t("project.overview.hideCompleted")}
              </label>
            ) : null}
          </div>
          {view === "tree" ? (
            <TabsView projectId={projectId!} hideCompleted={hideCompleted} />
          ) : view === "graph" ? (
            <Suspense fallback={<LoadingState />}>
              <ProjectGraphView projectId={projectId!} hideCompleted={hideCompleted} />
            </Suspense>
          ) : (
            cards
          )}
        </>
      )}
    </>
  );
}
