import { useTranslation } from "react-i18next";
import { REVIEW_COUNT_CAP, useReviewCount } from "../../lib/reviewCount";
import styles from "./ReviewCountTag.module.css";

export function ReviewCountTag({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const count = useReviewCount(projectId);
  if (count === undefined || count === 0) return null;
  return (
    <span className={styles.tag}>
      {count >= REVIEW_COUNT_CAP
        ? t("project.list.waitingMany")
        : t("project.list.waiting", { count })}
    </span>
  );
}
