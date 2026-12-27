import { Link, useLocation } from "react-router";
import { useTranslation } from "react-i18next";
import { useListHistoryInfinite } from "../../api/generated/history/history";
import type { Event } from "../../api/generated/model/event";
import { LoadMore } from "../../components/LoadMore";
import { ErrorState, LoadingState } from "../../components/states";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { eventTarget } from "./eventLinks";
import styles from "./HistoryList.module.css";

function HistoryItem({ projectId, event }: { projectId: string; event: Event }) {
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

  return (
    <li className={styles.item}>
      <div className={styles.header}>
        <span className={styles.action}>{action}</span>
        {target && target.path !== pathname ? (
          <Link to={target.path}>{t(`history.target.${target.kind}`)}</Link>
        ) : null}
      </div>
      <p className={styles.meta}>
        {t("history.list.meta", { actor, date: formatDateTime(event.occurred_at) })}
      </p>
      {event.reason ? <p className={styles.reason}>{event.reason}</p> : null}
    </li>
  );
}

/** A project's changes, newest first; narrowed to one resource when `resourceId` is given. */
export function HistoryList({ projectId, resourceId }: { projectId: string; resourceId?: string }) {
  const { t } = useTranslation();
  const history = useListHistoryInfinite(
    projectId,
    resourceId ? { resource_id: resourceId } : undefined,
    { query: cursorPaging },
  );

  if (history.isPending) return <LoadingState />;
  if (history.isLoadingError) {
    return <ErrorState error={history.error} onRetry={() => void history.refetch()} />;
  }
  const events = loadedItems(history.data);
  if (events.length === 0) return <p className={styles.empty}>{t("history.list.empty")}</p>;

  return (
    <>
      <ol className={styles.list} aria-label={t("history.list.label")}>
        {events.map((event) => (
          <HistoryItem key={event.id} projectId={projectId} event={event} />
        ))}
      </ol>
      <LoadMore
        hasNextPage={history.hasNextPage}
        isFetchingNextPage={history.isFetchingNextPage}
        onLoadMore={() => void history.fetchNextPage()}
        error={history.isFetchNextPageError ? history.error : undefined}
      />
    </>
  );
}
