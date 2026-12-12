import { useTranslation } from "react-i18next";
import styles from "./StatusBadge.module.css";

export function ArchivedBadge() {
  const { t } = useTranslation();
  return (
    <span className={styles.badge} data-status="archived">
      {t("common.status.archived")}
    </span>
  );
}
