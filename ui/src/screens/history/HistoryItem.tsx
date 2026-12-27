import { Link, useLocation } from "react-router";
import { useTranslation } from "react-i18next";
import type { Event } from "../../api/generated/model/event";
import { useActorLabels } from "../../lib/actors";
import { formatTime } from "../../lib/format";
import { eventTarget, subjectTarget } from "./eventLinks";
import styles from "./HistoryList.module.css";

/** One change; a submission or review keeps "Open submission" beside its task link. */
export function HistoryItem({
  projectId,
  event,
  subject,
}: {
  projectId: string;
  event: Event;
  subject?: string;
}) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  const { pathname } = useLocation();
  const target = eventTarget(projectId, event);
  // Keys cannot hold dots: `system.expire` reads as `systemExpire`.
  const actionKey = event.action.replace(/\.(\w)/g, (_, c: string) => c.toUpperCase());
  const action = t(`history.action.${actionKey}`, {
    defaultValue: event.action,
  });
  const actor = event.action.startsWith("system.")
    ? t("history.list.system")
    : actorLabel(event.actor_id);
  const subjectPath = subject === undefined ? null : subjectTarget(projectId, event);
  const keepsTargetLink =
    subject === undefined ||
    event.type === "submission.changed" ||
    event.type === "review.recorded";

  return (
    <li className={styles.item}>
      <div className={styles.header}>
        <span className={styles.action}>{action}</span>
        {subject !== undefined ? (
          subjectPath !== null && subjectPath !== pathname ? (
            <Link className={styles.subject} to={subjectPath}>
              {subject}
            </Link>
          ) : (
            <span className={styles.subject}>{subject}</span>
          )
        ) : null}
        {target && target.path !== pathname && keepsTargetLink ? (
          <Link to={target.path}>{t(`history.target.${target.kind}`)}</Link>
        ) : null}
      </div>
      <p className={styles.meta}>
        {t("history.list.meta", { actor, date: formatTime(event.occurred_at) })}
      </p>
      {event.reason ? <p className={styles.reason}>{event.reason}</p> : null}
    </li>
  );
}
