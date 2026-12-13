import { useId } from "react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import {
  useListSubmissionReviews,
  useListSubmissionsInfinite,
} from "../../api/generated/reviews/reviews";
import type { Review } from "../../api/generated/model/review";
import type { Submission } from "../../api/generated/model/submission";
import { LoadMore } from "../../components/LoadMore";
import { SubmissionStatusBadge } from "../../components/SubmissionStatusBadge";
import { ErrorState, LoadingState } from "../../components/states";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { submissionPath } from "./paths";
import styles from "./SubmissionHistory.module.css";

/** One review decision: who decided, when, and the reason they gave. */
export function ReviewEntry({ review }: { review: Review }) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  return (
    <div className={styles.review} data-decision={review.decision}>
      <p className={styles.decision}>
        {t(review.decision === "approve" ? "review.history.approved" : "review.history.rejected", {
          actor: actorLabel(review.actor_id),
          date: formatDateTime(review.created_at),
        })}
      </p>
      {review.reason ? <p className={styles.reason}>{review.reason}</p> : null}
    </div>
  );
}

function SubmissionItem({ projectId, submission }: { projectId: string; submission: Submission }) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  const reviews = useListSubmissionReviews(projectId, submission.id);

  return (
    <li className={styles.item}>
      <div className={styles.itemHeader}>
        <Link to={submissionPath(projectId, submission.id)}>
          {t(`review.kind.${submission.kind}`)}
        </Link>
        <SubmissionStatusBadge status={submission.status} />
      </div>
      <p className={styles.meta}>
        {t("review.history.meta", {
          producer: actorLabel(submission.producer_id),
          date: formatDateTime(submission.created_at),
        })}
      </p>
      {reviews.isLoadingError ? (
        <ErrorState error={reviews.error} onRetry={() => void reviews.refetch()} />
      ) : (
        reviews.data?.items.map((review) => <ReviewEntry key={review.id} review={review} />)
      )}
    </li>
  );
}

/** Every submission of a task, newest first, with each decision and its reason. */
export function SubmissionHistory({ projectId, taskId }: { projectId: string; taskId: string }) {
  const { t } = useTranslation();
  const headingId = useId();
  const submissions = useListSubmissionsInfinite(
    projectId,
    { task_id: taskId },
    { query: cursorPaging },
  );

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.title}>
        {t("review.history.title")}
      </h3>
      {submissions.isPending ? (
        <LoadingState />
      ) : !submissions.data ? (
        <ErrorState error={submissions.error} onRetry={() => void submissions.refetch()} />
      ) : loadedItems(submissions.data).length === 0 ? (
        <p className={styles.empty}>{t("review.history.empty")}</p>
      ) : (
        <>
          <ol className={styles.list}>
            {loadedItems(submissions.data).map((submission) => (
              <SubmissionItem key={submission.id} projectId={projectId} submission={submission} />
            ))}
          </ol>
          <LoadMore
            hasNextPage={submissions.hasNextPage}
            isFetchingNextPage={submissions.isFetchingNextPage}
            onLoadMore={() => void submissions.fetchNextPage()}
            error={submissions.isFetchNextPageError ? submissions.error : undefined}
          />
        </>
      )}
    </section>
  );
}
