import { useId } from "react";
import { useTranslation } from "react-i18next";
import { HistoryList } from "../../history/HistoryList";
import styles from "./TaskSessions.module.css";

export function TaskTimeline({ projectId, taskId }: { projectId: string; taskId: string }) {
  const { t } = useTranslation();
  const headingId = useId();
  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.title}>
        {t("task.timeline.title")}
      </h3>
      <HistoryList projectId={projectId} resourceId={taskId} />
    </section>
  );
}
