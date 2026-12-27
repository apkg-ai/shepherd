import { useState } from "react";
import { FolderOpen } from "lucide-react";
import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { keepPreviousData } from "@tanstack/react-query";
import { useListProjectsInfinite } from "../../api/generated/projects/projects";
import { ArchivedBadge } from "../../components/ArchivedBadge";
import { Button } from "../../components/Button";
import { Card, CardGrid } from "../../components/CardGrid";
import { CheckboxField } from "../../components/CheckboxField";
import { LoadMore } from "../../components/LoadMore";
import { PageHeader } from "../../components/PageHeader";
import { ProgressCounts } from "../../components/ProgressCounts";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { CreateProjectDialog } from "./CreateProjectDialog";
import { ImportProjectDialog } from "./ImportProjectDialog";
import styles from "./ProjectListScreen.module.css";

type OpenDialog = "create" | "import" | null;

export function ProjectListScreen() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [showArchived, setShowArchived] = useState(false);
  const projects = useListProjectsInfinite(showArchived ? { include_archived: true } : undefined, {
    query: { ...cursorPaging, placeholderData: keepPreviousData },
  });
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
      <div className={styles.toolbar}>
        <CheckboxField
          label={t("project.list.showArchived")}
          checked={showArchived}
          onChange={setShowArchived}
        />
      </div>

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
              tags={
                project.epic_counts.total > 0 ? (
                  <ProgressCounts counts={project.epic_counts} />
                ) : undefined
              }
              meta={t("project.overview.epicCount", { count: project.epic_counts.total })}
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
