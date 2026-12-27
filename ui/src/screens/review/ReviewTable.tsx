import { CircleCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { ShowMore } from "../../components/ShowMore";
import { EmptyState } from "../../components/states";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime, formatRelative } from "../../lib/format";
import { useRenderLimit } from "../../lib/useRenderLimit";
import { QUEUE_CAP, useRowContext, type ReviewRow } from "./useReviewQueue";
import styles from "./ReviewTable.module.css";

const KIND_KEY: Record<ReviewRow["kind"], string> = {
  epicProposal: "review.table.kindEpicProposal",
  taskProposal: "review.table.kindTaskProposal",
  plan: "review.table.kindPlan",
  work: "review.table.kindWork",
};

interface ReviewTableProps {
  projectId: string;
  rows: ReviewRow[];
  empty: string;
  capped?: boolean;
}

export function ReviewTable({ projectId, rows, empty, capped = false }: ReviewTableProps) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  const { visible, remaining, showMore } = useRenderLimit(rows);
  const context = useRowContext(projectId, visible);

  if (rows.length === 0) {
    return <EmptyState title={empty} icon={<CircleCheck />} />;
  }

  return (
    <>
      {capped ? (
        <p className={styles.notice} role="status">
          {t("review.queue.capped", { count: QUEUE_CAP })}
        </p>
      ) : null}
      <div className={styles.scroll}>
        <table className={styles.table}>
          <thead>
            <tr>
              <th>{t("review.table.item")}</th>
              <th>{t("review.table.kind")}</th>
              <th>{t("review.table.where")}</th>
              <th>{t("review.table.from")}</th>
              <th>{t("review.table.reviewer")}</th>
              <th>{t("review.table.waiting")}</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((row) => {
              const { title, epicTitle, goalTitle } = context(row);
              const where = [goalTitle, epicTitle].filter(Boolean).join(" › ");
              return (
                <tr key={row.id}>
                  <td>
                    <Link to={row.to}>{title ?? t("review.queue.taskLoading")}</Link>
                  </td>
                  <td>{t(KIND_KEY[row.kind])}</td>
                  <td>{where || t("review.table.none")}</td>
                  <td>{row.producerId ? actorLabel(row.producerId) : t("review.table.none")}</td>
                  <td>
                    {row.reviewer === "human"
                      ? t("review.reviewer.human")
                      : t("review.reviewer.agent")}
                  </td>
                  <td>
                    <time dateTime={row.since} title={formatDateTime(row.since)}>
                      {formatRelative(row.since)}
                    </time>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <ShowMore remaining={remaining} onClick={showMore} />
    </>
  );
}
