import { useId } from "react";
import { Link, useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { useGetSubmission, useListSubmissionReviews } from "../../api/generated/reviews/reviews";
import { useGetTask } from "../../api/generated/tasks/tasks";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { DetailLayout } from "../../components/DetailLayout";
import { PageHeader } from "../../components/PageHeader";
import { SubmissionStatusBadge } from "../../components/SubmissionStatusBadge";
import { ErrorState, LoadingState } from "../../components/states";
import sidePanel from "../../components/SidePanel.module.css";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime } from "../../lib/format";
import { ReviewActions } from "./ReviewActions";
import { ReviewEntry } from "./SubmissionHistory";
import { SubmissionComparison } from "./SubmissionComparison";
import { SubmittedContent } from "./SubmittedContent";
import styles from "./SubmissionDetailScreen.module.css";

export function SubmissionDetailScreen() {
  const { t } = useTranslation();
  const { projectId, submissionId } = useParams<{ projectId: string; submissionId: string }>();
  const reviewsId = useId();
  const decisionId = useId();
  const detailsId = useId();
  const actorLabel = useActorLabels();
  const project = useGetProject(projectId!);
  const submission = useGetSubmission(projectId!, submissionId!);
  const task = useGetTask(projectId!, submission.data?.task_id ?? "", {
    query: { enabled: Boolean(submission.data) },
  });
  const reviews = useListSubmissionReviews(projectId!, submissionId!);

  if (submission.isLoadingError) {
    return <ErrorState error={submission.error} onRetry={() => void submission.refetch()} />;
  }
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (task.isLoadingError) {
    return <ErrorState error={task.error} onRetry={() => void task.refetch()} />;
  }
  if (project.isPending || submission.isPending || task.isPending) return <LoadingState />;

  const item = submission.data;
  const pending = item.status === "pending";

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: t("review.queue.title"), to: `/projects/${projectId}/review` },
          { label: t(`review.kind.${item.kind}`) },
        ]}
      />
      <PageHeader
        title={t(`review.kind.${item.kind}`)}
        description={t("review.detail.forTask", { task: task.data.title })}
      />

      <DetailLayout
        aside={
          <div className={sidePanel.panel}>
            <section className={sidePanel.section} aria-labelledby={decisionId}>
              <h3 id={decisionId} className={sidePanel.heading}>
                {t("review.detail.decision")}
              </h3>
              <SubmissionStatusBadge status={item.status} />
              {pending ? (
                <ReviewActions projectId={projectId!} submission={item} task={task.data} />
              ) : (
                <p className={styles.notice}>{t(`review.closed.${item.status}`)}</p>
              )}
            </section>
            <section className={sidePanel.section} aria-labelledby={detailsId}>
              <h3 id={detailsId} className={sidePanel.heading}>
                {t("review.detail.details")}
              </h3>
              <dl className={sidePanel.facts}>
                <dt>{t("review.detail.task")}</dt>
                <dd>
                  <Link to={`/projects/${projectId}/tasks/${task.data.id}`}>{task.data.title}</Link>
                </dd>
                <dt>{t("review.detail.producer")}</dt>
                <dd>{actorLabel(item.producer_id)}</dd>
                <dt>{t("review.detail.submitted")}</dt>
                <dd>{formatDateTime(item.created_at)}</dd>
                <dt>{t("review.detail.policy")}</dt>
                <dd>{t(`review.policy.${item.policy}`)}</dd>
                <dt>{t("review.detail.context")}</dt>
                <dd>
                  {t("review.detail.contextValue", { revision: item.created_context_revision })}
                </dd>
              </dl>
            </section>
          </div>
        }
      >
        <SubmittedContent projectId={projectId!} submission={item} />
        <SubmissionComparison projectId={projectId!} submission={item} />

        <section className={styles.section} aria-labelledby={reviewsId}>
          <h3 id={reviewsId} className={styles.title}>
            {t("review.detail.reviews")}
          </h3>
          {reviews.isLoadingError ? (
            <ErrorState error={reviews.error} onRetry={() => void reviews.refetch()} />
          ) : reviews.data && reviews.data.items.length > 0 ? (
            reviews.data.items.map((review) => <ReviewEntry key={review.id} review={review} />)
          ) : reviews.data ? (
            <p className={styles.muted}>{t("review.detail.noReviews")}</p>
          ) : (
            <LoadingState />
          )}
        </section>
      </DetailLayout>
    </>
  );
}
