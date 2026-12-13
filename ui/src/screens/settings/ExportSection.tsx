import { useId } from "react";
import { useTranslation } from "react-i18next";
import type { Project } from "../../api/generated/model/project";
import { getExportProjectUrl } from "../../api/generated/portability/portability";
import buttonStyles from "../../components/Button.module.css";
import { exportFileName } from "./exportFileName";
import styles from "./ProjectSettingsScreen.module.css";

export function ExportSection({ project }: { project: Project }) {
  const { t } = useTranslation();
  const headingId = useId();

  return (
    <section aria-labelledby={headingId} className={styles.section}>
      <h2 id={headingId} className={styles.heading}>
        {t("settings.export.title")}
      </h2>
      <p className={styles.intro}>{t("settings.export.description")}</p>
      {/* A plain download: the browser streams the export straight to disk. */}
      <a
        className={`${buttonStyles.button} ${buttonStyles.secondary}`}
        href={getExportProjectUrl(project.id)}
        download={exportFileName(project.name)}
      >
        {t("settings.export.download")}
      </a>
    </section>
  );
}
