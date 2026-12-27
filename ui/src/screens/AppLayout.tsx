import { useTranslation } from "react-i18next";
import { Outlet, useParams } from "react-router";
import { useGetProject } from "../api/generated/projects/projects";
import { ErrorState, LoadingState } from "../components/states";
import { useProjectEvents } from "../lib/useProjectEvents";
import { ProjectSidebar } from "./ProjectSidebar";
import styles from "./AppLayout.module.css";

export function AppLayout() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  const connection = useProjectEvents(projectId!);

  // A failed background refetch keeps the page, and any draft on it, mounted.
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  // Screens load their snapshots after the feed opens, so no change can fall between (plan/08).
  if (project.isPending || connection === "connecting") return <LoadingState />;

  return (
    <div className={styles.layout}>
      <ProjectSidebar project={project.data} />
      <div className={styles.content}>
        {connection === "reconnecting" ? (
          <p role="status" className={styles.reconnecting}>
            {t("connection.state.reconnecting")}
          </p>
        ) : null}
        <Outlet />
      </div>
    </div>
  );
}
