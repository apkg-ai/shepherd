import { useTranslation } from "react-i18next";
import { useParams } from "react-router";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { PageHeader } from "../../components/PageHeader";
import { ErrorState, LoadingState } from "../../components/states";
import { ArchiveProjectSection } from "./ArchiveProjectSection";
import { ExportSection } from "./ExportSection";
import { ProjectDefaultsForm } from "./ProjectDefaultsForm";
import { TaskTypeRegistry } from "./TaskTypeRegistry";
import styles from "./ProjectSettingsScreen.module.css";

export function ProjectSettingsScreen() {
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
          { label: t("settings.page.title") },
        ]}
      />
      <PageHeader title={t("settings.page.title")} description={t("settings.page.description")} />
      {project.data.archived ? <p className={styles.note}>{t("settings.page.archived")}</p> : null}
      <ProjectDefaultsForm key={projectId} project={project.data} />
      <TaskTypeRegistry projectId={projectId!} readOnly={project.data.archived} />
      <ExportSection project={project.data} />
      {project.data.archived ? null : <ArchiveProjectSection project={project.data} />}
    </>
  );
}
