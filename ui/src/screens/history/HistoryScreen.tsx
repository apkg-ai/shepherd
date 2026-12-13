import { useTranslation } from "react-i18next";
import { useParams } from "react-router";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { PageHeader } from "../../components/PageHeader";
import { ErrorState, LoadingState } from "../../components/states";
import { HistoryList } from "./HistoryList";

export function HistoryScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: t("history.page.title") },
        ]}
      />
      <PageHeader title={t("history.page.title")} description={t("history.page.description")} />
      <HistoryList projectId={projectId!} />
    </>
  );
}
