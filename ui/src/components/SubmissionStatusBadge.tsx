import { useTranslation } from "react-i18next";
import type { SubmissionStatus } from "../api/generated/model/submissionStatus";
import styles from "./StatusBadge.module.css";

// Reuses the entity palette: waiting, done, refused; withdrawn stays neutral.
const TONE: Record<SubmissionStatus, string | undefined> = {
  pending: "proposed",
  accepted: "done",
  rejected: "cancelled",
  withdrawn: undefined,
};

export function SubmissionStatusBadge({ status }: { status: SubmissionStatus }) {
  const { t } = useTranslation();
  return (
    <span className={styles.badge} data-status={TONE[status]}>
      {t(`review.status.${status}`)}
    </span>
  );
}
