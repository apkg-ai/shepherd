import { useId } from "react";
import { useTranslation } from "react-i18next";
import { HistoryList } from "./HistoryList";
import styles from "./HistoryList.module.css";

/** One task's or epic's own changes, newest first. */
export function Timeline({ projectId, resourceId }: { projectId: string; resourceId: string }) {
  const { t } = useTranslation();
  const headingId = useId();
  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.title}>
        {t("history.timeline.title")}
      </h3>
      <HistoryList projectId={projectId} resourceId={resourceId} headingLevel={4} />
    </section>
  );
}
