import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { ArchivedBadge } from "../../../components/ArchivedBadge";
import { PhaseBadge } from "../../../components/PhaseBadge";
import { ShowMore } from "../../../components/ShowMore";
import { StatusBadge } from "../../../components/StatusBadge";
import { useActorLabels } from "../../../lib/actors";
import { formatDateTime, formatRelative } from "../../../lib/format";
import { useRenderLimit } from "../../../lib/useRenderLimit";
import type { TaskRow } from "./filterTasks";
import styles from "./TaskTable.module.css";

interface TaskTableProps {
  projectId: string;
  rows: TaskRow[];
}

export function TaskTable({ projectId, rows }: TaskTableProps) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  const { visible, remaining, showMore } = useRenderLimit(rows);

  return (
    <>
      <div className={styles.scroll}>
        <table className={styles.table}>
          <thead>
            <tr>
              <th>{t("task.table.task")}</th>
              <th>{t("task.table.status")}</th>
              <th>{t("task.table.phase")}</th>
              <th>{t("task.table.type")}</th>
              <th>{t("task.table.where")}</th>
              <th>{t("task.table.claimedBy")}</th>
              <th>{t("task.table.updated")}</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((row) => {
              const where = [row.goalTitle, row.epicTitle].filter(Boolean).join(" › ");
              return (
                <tr key={row.task.id}>
                  <td>
                    <Link to={`/projects/${projectId}/tasks/${row.task.id}`}>{row.task.title}</Link>
                  </td>
                  <td>
                    <StatusBadge status={row.task.status} />
                    {row.task.archived ? <ArchivedBadge /> : null}
                  </td>
                  <td>
                    <PhaseBadge phase={row.task.phase} />
                  </td>
                  <td>{row.typeLabel}</td>
                  <td>{where || t("review.table.none")}</td>
                  <td>
                    {row.claim ? (
                      <span
                        title={t("task.table.claimUntil", {
                          time: formatDateTime(row.claim.expires_at),
                        })}
                      >
                        {actorLabel(row.claim.actor_id)}
                      </span>
                    ) : (
                      t("review.table.none")
                    )}
                  </td>
                  <td>
                    <time
                      dateTime={row.task.updated_at}
                      title={formatDateTime(row.task.updated_at)}
                    >
                      {formatRelative(row.task.updated_at)}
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
