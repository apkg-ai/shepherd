import { useQueries, useQuery } from "@tanstack/react-query";
import { CircleCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { getListSubmissionsQueryKey, listSubmissions } from "../../api/generated/reviews/reviews";
import { getGetTaskQueryOptions } from "../../api/generated/tasks/tasks";
import type { ListSubmissionsParams } from "../../api/generated/model/listSubmissionsParams";
import type { Submission } from "../../api/generated/model/submission";
import type { SubmissionKind } from "../../api/generated/model/submissionKind";
import { Card, CardGrid } from "../../components/CardGrid";
import badgeStyles from "../../components/StatusBadge.module.css";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime } from "../../lib/format";
import { submissionPath } from "./paths";
import styles from "./ReviewQueueScreen.module.css";

export type PolicyFilter = "human" | "agent" | "all";

const QUEUE_CAP = 1000;
const PAGE = 200;

/**
 * Pending submissions of a kind, oldest first. The API lists newest first
 * with no other order, so every page is read (a task has at most one pending
 * submission) and the oldest QUEUE_CAP are shown.
 */
function usePendingQueue(projectId: string, kind: SubmissionKind, policy: PolicyFilter) {
  const params: ListSubmissionsParams = {
    status: "pending",
    kind,
    ...(policy !== "all" && { policy }),
  };
  return useQuery({
    queryKey: [...getListSubmissionsQueryKey(projectId, params), "queue"],
    queryFn: async ({ signal }) => {
      const items: Submission[] = [];
      let cursor: string | undefined;
      do {
        const page = await listSubmissions(
          projectId,
          { ...params, cursor, limit: PAGE },
          { signal },
        );
        items.push(...page.items);
        cursor = page.next_cursor;
      } while (cursor);
      items.sort((a, b) => Date.parse(a.created_at) - Date.parse(b.created_at));
      return { items: items.slice(0, QUEUE_CAP), capped: items.length > QUEUE_CAP };
    },
  });
}

export function PendingSubmissions({
  projectId,
  kind,
  policy,
}: {
  projectId: string;
  kind: SubmissionKind;
  policy: PolicyFilter;
}) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  const queue = usePendingQueue(projectId, kind, policy);
  const taskIds = [...new Set(queue.data?.items.map((item) => item.task_id))];
  const titles = useQueries({
    queries: taskIds.map((id) => getGetTaskQueryOptions(projectId, id)),
    combine: (results) =>
      new Map(
        results.map((r, index) => [
          taskIds[index],
          r.data?.title ?? (r.isLoadingError ? t("review.queue.taskUnavailable") : undefined),
        ]),
      ),
  });

  if (queue.isPending) return <LoadingState />;
  if (queue.isLoadingError) {
    return <ErrorState error={queue.error} onRetry={() => void queue.refetch()} />;
  }
  if (queue.data.items.length === 0) {
    return <EmptyState title={t("review.queue.empty")} icon={<CircleCheck />} />;
  }

  return (
    <>
      {queue.data.capped ? (
        <p className={styles.notice} role="status">
          {t("review.queue.capped", { count: QUEUE_CAP })}
        </p>
      ) : null}
      <CardGrid>
        {queue.data.items.map((item) => (
          <Card
            key={item.id}
            to={submissionPath(projectId, item.id)}
            title={titles.get(item.task_id) ?? t("review.queue.taskLoading")}
            description={item.policy === "agent" ? t("review.queue.agentOnly") : undefined}
            meta={t("review.history.meta", {
              producer: actorLabel(item.producer_id),
              date: formatDateTime(item.created_at),
            })}
            tags={
              item.policy === "agent" ? (
                <span className={badgeStyles.badge} data-status="open">
                  {t("review.queue.agentBadge")}
                </span>
              ) : undefined
            }
          />
        ))}
      </CardGrid>
    </>
  );
}
