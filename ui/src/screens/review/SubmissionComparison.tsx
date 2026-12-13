import { useId } from "react";
import { Link } from "react-router";
import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  getGetDocumentQueryOptions,
  getGetDocumentRevisionQueryOptions,
} from "../../api/generated/documents/documents";
import { useListSubmissionReviews, useListSubmissions } from "../../api/generated/reviews/reviews";
import type { Submission } from "../../api/generated/model/submission";
import { ErrorState, LoadingState } from "../../components/states";
import { formatDateTime } from "../../lib/format";
import { compareByDocument, type Change } from "./compare";
import { LineDiff } from "./LineDiff";
import { submissionPath } from "./paths";
import styles from "./SubmissionComparison.module.css";

const isBefore = (a: string, b: string) => Date.parse(a) < Date.parse(b);

function useRevisions(projectId: string, ids: readonly string[]) {
  return useQueries({
    queries: ids.map((id) => getGetDocumentRevisionQueryOptions(projectId, id)),
    combine: (results) => ({
      data: results.every((r) => r.data) ? results.map((r) => r.data!) : undefined,
      error: results.find((r) => r.error)?.error,
    }),
  });
}

/**
 * What changed since the newest earlier rejected submission of the same kind:
 * its rejection reason and a line diff of every document cited by both.
 */
export function SubmissionComparison({
  projectId,
  submission,
}: {
  projectId: string;
  submission: Submission;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const rejected = useListSubmissions(projectId, {
    task_id: submission.task_id,
    kind: submission.kind,
    status: "rejected",
    limit: 50,
  });
  const prior = rejected.data?.items.find(
    (candidate) =>
      candidate.id !== submission.id && isBefore(candidate.created_at, submission.created_at),
  );
  const reviews = useListSubmissionReviews(projectId, prior?.id ?? "", undefined, {
    query: { enabled: Boolean(prior) },
  });
  const before = useRevisions(projectId, prior?.document_revision_ids ?? []);
  const after = useRevisions(projectId, submission.document_revision_ids);
  const documents =
    before.data && after.data && prior ? compareByDocument(before.data, after.data) : [];
  const titles = useQueries({
    queries: documents.map((d) => getGetDocumentQueryOptions(projectId, d.documentId)),
    combine: (results) =>
      results.map(
        (r) =>
          r.data?.title ??
          t(r.isLoadingError ? "review.compare.titleUnavailable" : "review.compare.untitled"),
      ),
  });

  if (rejected.isLoadingError) {
    return <ErrorState error={rejected.error} onRetry={() => void rejected.refetch()} />;
  }
  if (rejected.isPending) return null;
  if (!prior) return null;
  const rejection = reviews.data?.items.find((review) => review.decision === "reject");

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.title}>
        {t("review.compare.title")}
      </h3>
      <p className={styles.intro}>
        {t("review.compare.against", { date: formatDateTime(prior.created_at) })}{" "}
        <Link to={submissionPath(projectId, prior.id)}>{t("review.compare.openPrior")}</Link>
      </p>
      {reviews.isLoadingError ? (
        <ErrorState error={reviews.error} onRetry={() => void reviews.refetch()} />
      ) : rejection?.reason ? (
        <blockquote className={styles.reason}>
          <p className={styles.reasonLabel}>{t("review.compare.reason")}</p>
          <p>{rejection.reason}</p>
        </blockquote>
      ) : null}
      {before.error || after.error ? (
        <ErrorState error={before.error ?? after.error} />
      ) : !before.data || !after.data ? (
        <LoadingState />
      ) : (
        <ul className={styles.list}>
          {documents.map((document, index) => (
            <li key={document.documentId}>
              <h4 className={styles.document}>{titles[index]}</h4>
              {document.changes.map((change) => (
                <ChangeView key={changeKey(change)} change={change} />
              ))}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

const changeKey = (change: Change) =>
  change.kind === "changed"
    ? `${change.before.id}:${change.after.id}`
    : change.kind === "unchanged"
      ? change.revision.id
      : change.kind === "added"
        ? change.after.id
        : change.before.id;

function ChangeView({ change }: { change: Change }) {
  const { t } = useTranslation();
  if (change.kind === "added") {
    return (
      <p className={styles.note}>{t("review.compare.added", { number: change.after.number })}</p>
    );
  }
  if (change.kind === "removed") {
    return (
      <p className={styles.note}>{t("review.compare.removed", { number: change.before.number })}</p>
    );
  }
  if (change.kind === "unchanged") {
    return (
      <p className={styles.note}>
        {t("review.compare.unchanged", { number: change.revision.number })}
      </p>
    );
  }
  return (
    <>
      <p className={styles.note}>
        {t("review.compare.revisions", { from: change.before.number, to: change.after.number })}
      </p>
      <LineDiff before={change.before.body} after={change.after.body} />
    </>
  );
}
