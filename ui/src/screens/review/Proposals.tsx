import { useId } from "react";
import { CircleCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useListEpicsInfinite } from "../../api/generated/epics/epics";
import { useListTasksInfinite } from "../../api/generated/tasks/tasks";
import { Card, CardGrid } from "../../components/CardGrid";
import { LoadMore } from "../../components/LoadMore";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import styles from "./ReviewQueueScreen.module.css";

/** Proposed epics and tasks, oldest first as the API lists them; accepting happens on their pages. */
export function Proposals({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const epicsId = useId();
  const tasksId = useId();
  const epics = useListEpicsInfinite(projectId, { status: "proposed" }, { query: cursorPaging });
  const tasks = useListTasksInfinite(projectId, { status: "proposed" }, { query: cursorPaging });

  if (epics.isPending || tasks.isPending) return <LoadingState />;
  if (!epics.data) {
    return <ErrorState error={epics.error} onRetry={() => void epics.refetch()} />;
  }
  if (!tasks.data) {
    return <ErrorState error={tasks.error} onRetry={() => void tasks.refetch()} />;
  }
  const proposedEpics = loadedItems(epics.data);
  const proposedTasks = loadedItems(tasks.data);
  if (proposedEpics.length === 0 && proposedTasks.length === 0) {
    return <EmptyState title={t("review.queue.noProposals")} icon={<CircleCheck />} />;
  }

  return (
    <>
      {proposedEpics.length > 0 ? (
        <section aria-labelledby={epicsId} className={styles.group}>
          <h3 id={epicsId} className={styles.groupTitle}>
            {t("review.queue.proposedEpics")}
          </h3>
          <CardGrid>
            {proposedEpics.map((epic) => (
              <Card
                key={epic.id}
                to={`/projects/${projectId}/epics/${epic.id}`}
                title={epic.title}
                meta={t("review.queue.proposedOn", { date: formatDateTime(epic.created_at) })}
              />
            ))}
          </CardGrid>
          <LoadMore
            hasNextPage={epics.hasNextPage}
            isFetchingNextPage={epics.isFetchingNextPage}
            onLoadMore={() => void epics.fetchNextPage()}
            error={epics.isFetchNextPageError ? epics.error : undefined}
          />
        </section>
      ) : null}
      {proposedTasks.length > 0 ? (
        <section aria-labelledby={tasksId} className={styles.group}>
          <h3 id={tasksId} className={styles.groupTitle}>
            {t("review.queue.proposedTasks")}
          </h3>
          <CardGrid>
            {proposedTasks.map((task) => (
              <Card
                key={task.id}
                to={`/projects/${projectId}/tasks/${task.id}`}
                title={task.title}
                meta={t("review.queue.proposedOn", { date: formatDateTime(task.created_at) })}
              />
            ))}
          </CardGrid>
          <LoadMore
            hasNextPage={tasks.hasNextPage}
            isFetchingNextPage={tasks.isFetchingNextPage}
            onLoadMore={() => void tasks.fetchNextPage()}
            error={tasks.isFetchNextPageError ? tasks.error : undefined}
          />
        </section>
      ) : null}
    </>
  );
}
