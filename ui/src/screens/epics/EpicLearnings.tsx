import { useId } from "react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import { useListEpicLearningsInfinite } from "../../api/generated/sessions/sessions";
import { LoadMore } from "../../components/LoadMore";
import { Markdown } from "../../components/Markdown";
import { ErrorState, LoadingState } from "../../components/states";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import styles from "./EpicLearnings.module.css";

/** An epic's accepted learnings, newest first, each linking to the task that reported it. */
export function EpicLearnings({
  projectId,
  epicId,
  memory,
  taskTitles,
}: {
  projectId: string;
  epicId: string;
  memory: boolean;
  taskTitles: ReadonlyMap<string, string>;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const actorLabel = useActorLabels();
  const learnings = useListEpicLearningsInfinite(projectId, epicId, undefined, {
    query: cursorPaging,
  });
  const items = loadedItems(learnings.data);

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.title}>
        {t("epic.learnings.title")}
      </h3>
      {memory ? null : <p className={styles.note}>{t("epic.learnings.memoryOff")}</p>}
      {learnings.isPending ? (
        <LoadingState />
      ) : !learnings.data ? (
        <ErrorState error={learnings.error} onRetry={() => void learnings.refetch()} />
      ) : items.length === 0 ? (
        <p className={styles.empty}>{t("epic.learnings.empty")}</p>
      ) : (
        <>
          <ul className={styles.list}>
            {items.map((learning) => (
              <li key={learning.session_id} className={styles.item}>
                <Markdown>{learning.body}</Markdown>
                <p className={styles.meta}>
                  {t("epic.learnings.meta", {
                    actor: actorLabel(learning.actor_id),
                    date: formatDateTime(learning.recorded_at),
                  })}
                </p>
                <Link
                  className={styles.taskLink}
                  to={`/projects/${projectId}/tasks/${learning.task_id}`}
                >
                  {taskTitles.get(learning.task_id) ?? t("epic.learnings.taskFallback")}
                </Link>
              </li>
            ))}
          </ul>
          <LoadMore
            hasNextPage={learnings.hasNextPage}
            isFetchingNextPage={learnings.isFetchingNextPage}
            onLoadMore={() => void learnings.fetchNextPage()}
            error={learnings.isFetchNextPageError ? learnings.error : undefined}
          />
        </>
      )}
    </section>
  );
}
