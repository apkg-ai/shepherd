import { useId, useMemo } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Link } from "react-router";
import { formatRelative } from "../../../lib/format";
import { KIND_KEY } from "../../review/kindKeys";
import {
  QUEUE_CAP,
  useReviewQueue,
  useRowContext,
  type QueueTab,
  type ReviewRow,
} from "../../review/useReviewQueue";
import { AttentionGroup } from "./AttentionGroup";
import styles from "../NeedsAttention.module.css";

const TABS: readonly QueueTab[] = ["proposals", "plans", "work"];

export function WaitingGroup({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const titleId = useId();
  const queue = useReviewQueue(projectId, "human");
  const rows = useMemo(
    () =>
      [...queue.tabs.proposals, ...queue.tabs.plans, ...queue.tabs.work].sort(
        (a, b) => Date.parse(a.since) - Date.parse(b.since),
      ),
    [queue.tabs],
  );
  // The review page defaults to the proposals tab and the human policy, so both stay out of the URL.
  const firstTab = TABS.find((tab) => queue.tabs[tab].length > 0);
  const queueTo =
    firstTab && firstTab !== "proposals"
      ? `/projects/${projectId}/review?tab=${firstTab}`
      : `/projects/${projectId}/review`;

  return (
    <AttentionGroup
      titleId={titleId}
      title={t(
        queue.capped ? "project.attention.waitingTitleCapped" : "project.attention.waitingTitle",
        { count: rows.length },
      )}
      status={queue.status}
      error={queue.error}
      retry={queue.retry}
      empty={
        queue.capped
          ? t("project.attention.waitingCappedEmpty", { count: QUEUE_CAP })
          : t("project.attention.waitingEmpty")
      }
      rows={rows}
      footer={
        <>
          {/* Only the oldest pending submissions are read, so a newer one may need the owner. */}
          {queue.capped && rows.length > 0 ? (
            <p className={styles.note}>
              {t("project.attention.waitingCapped", { count: QUEUE_CAP })}
            </p>
          ) : null}
          <Link className={styles.footerLink} to={queueTo}>
            {t("project.attention.openQueue")}
          </Link>
        </>
      }
    >
      {(visible) => <WaitingRows projectId={projectId} rows={visible} />}
    </AttentionGroup>
  );
}

function WaitingRows({ projectId, rows }: { projectId: string; rows: ReviewRow[] }) {
  const { t } = useTranslation();
  const context = useRowContext(projectId, rows);
  return (
    <ul className={styles.rows}>
      {rows.map((row) => (
        <li key={row.id} className={styles.row}>
          <Link to={row.to}>{context(row).title ?? t("review.queue.taskLoading")}</Link>
          <span className={styles.meta}>
            <Trans
              i18nKey="project.attention.waitingMeta"
              values={{ kind: t(KIND_KEY[row.kind]), time: formatRelative(row.since) }}
              components={{ time: <time dateTime={row.since} /> }}
            />
          </span>
        </li>
      ))}
    </ul>
  );
}
