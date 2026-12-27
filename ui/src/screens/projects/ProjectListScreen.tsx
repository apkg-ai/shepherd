import { useState } from "react";
import { FolderOpen } from "lucide-react";
import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { keepPreviousData } from "@tanstack/react-query";
import { useListProjectsInfinite } from "../../api/generated/projects/projects";
import { ArchivedBadge } from "../../components/ArchivedBadge";
import { Button } from "../../components/Button";
import { Card, CardGrid } from "../../components/CardGrid";
import { FilterBar } from "../../components/FilterBar";
import { LoadMore } from "../../components/LoadMore";
import { PageHeader } from "../../components/PageHeader";
import { ProgressCounts } from "../../components/ProgressCounts";
import { Segmented } from "../../components/Segmented";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { useSearchParam } from "../../lib/useSearchParam";
import { CreateProjectDialog } from "./CreateProjectDialog";
import { ImportProjectDialog } from "./ImportProjectDialog";
import { ReviewCountTag } from "./ReviewCountTag";
import styles from "./ProjectListScreen.module.css";

type OpenDialog = "create" | "import" | null;
type ShowFilter = "active" | "all";

export function ProjectListScreen() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [show, setShow] = useSearchParam<ShowFilter>("show", ["active", "all"], "active");
  const projects = useListProjectsInfinite(
    show === "all" ? { include_archived: true } : undefined,
    {
      query: { ...cursorPaging, placeholderData: keepPreviousData },
    },
  );
  const [dialog, setDialog] = useState<OpenDialog>(null);

  if (projects.isPending) return <LoadingState />;
  if (projects.isLoadingError) {
    return <ErrorState error={projects.error} onRetry={() => void projects.refetch()} />;
  }

  const allItems = loadedItems(projects.data);
  const createButton = (label: string) => (
    <Button variant="primary" onClick={() => setDialog("create")}>
      {label}
    </Button>
  );
  const importButton = (
    <Button onClick={() => setDialog("import")}>{t("project.list.import")}</Button>
  );

  return (
    <>
      <PageHeader
        title={t("project.list.title")}
        description={t("project.list.description")}
        actions={
          <>
            {importButton}
            {createButton(t("project.list.create"))}
          </>
        }
      />
      <FilterBar>
        <Segmented
          label={t("project.list.show")}
          showLabel
          options={[
            { value: "active", label: t("project.list.showActive") },
            { value: "all", label: t("project.list.showAll") },
          ]}
          value={show}
          onChange={setShow}
        />
      </FilterBar>

      {allItems.length === 0 ? (
        <EmptyState title={t("project.list.emptyTitle")} icon={<FolderOpen />}>
          <p className={styles.emptyText}>{t("project.list.emptyText")}</p>
          <div className={styles.emptyActions}>
            {createButton(t("project.list.emptyCta"))}
            {importButton}
          </div>
        </EmptyState>
      ) : (
        <CardGrid>
          {allItems.map((project) => (
            <Card
              key={project.id}
              to={`/projects/${project.id}`}
              title={project.name}
              description={project.description || undefined}
              badge={project.archived ? <ArchivedBadge /> : undefined}
              tags={<ReviewCountTag projectId={project.id} />}
              meta={
                project.epic_counts.total > 0 ? (
                  <ProgressCounts counts={project.epic_counts} unit="epic" />
                ) : (
                  t("project.list.noEpics")
                )
              }
            />
          ))}
        </CardGrid>
      )}
      <LoadMore
        hasNextPage={projects.hasNextPage}
        isFetchingNextPage={projects.isFetchingNextPage}
        onLoadMore={() => void projects.fetchNextPage()}
      />

      <CreateProjectDialog
        open={dialog === "create"}
        onClose={() => setDialog(null)}
        onCreated={(id) => void navigate(`/projects/${id}`)}
      />
      <ImportProjectDialog open={dialog === "import"} onClose={() => setDialog(null)} />
    </>
  );
}
