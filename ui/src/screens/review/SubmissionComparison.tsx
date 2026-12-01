import { useId } from "react";
import { Link } from "react-router";
import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  getGetDocumentQueryOptions,
  getGetDocumentRevisionQueryOptions,
} from "../../api/generated/documents/documents";
import { useListSubmissionReviews, useListSubmissions } from "../../api/generated/reviews/reviews";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import type { Submission } from "../../api/generated/model/submission";
import { ErrorState, LoadingState } from "../../components/states";
import { formatDateTime } from "../../lib/format";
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

interface Pair {
  documentId: string;
  before?: DocumentRevision;
  after?: DocumentRevision;
}

function pairByDocument(before: DocumentRevision[], after: DocumentRevision[]): Pair[] {
  const pairs = new Map<string, Pair>();
  for (const revision of after)
    pairs.set(revision.document_id, { documentId: revision.document_id, after: revision });
  for (const revision of before) {
    const pair = pairs.get(revision.document_id) ?? { documentId: revision.document_id };
    pairs.set(revision.document_id, { ...pair, before: revision });
  }
  return [...pairs.values()];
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
  const pairs = before.data && after.data && prior ? pairByDocument(before.data, after.data) : [];
  const titles = useQueries({
    queries: pairs.map((pair) => getGetDocumentQueryOptions(projectId, pair.documentId)),
    combine: (results) =>
      new Map(results.flatMap((r) => (r.data ? [[r.data.id, r.data.title]] : []))),
  });

  if (rejected.isError) return <ErrorState error={rejected.error} />;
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
      {rejection?.reason ? (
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
          {pairs.map((pair) => {
            const title = titles.get(pair.documentId) ?? t("review.compare.untitled");
            return (
              <li key={pair.documentId}>
                <h4 className={styles.document}>{title}</h4>
                {!pair.before ? (
                  <p className={styles.note}>{t("review.compare.added")}</p>
                ) : !pair.after ? (
                  <p className={styles.note}>{t("review.compare.removed")}</p>
                ) : pair.before.id === pair.after.id ? (
                  <p className={styles.note}>{t("review.compare.unchanged")}</p>
                ) : (
                  <>
                    <p className={styles.note}>
                      {t("review.compare.revisions", {
                        from: pair.before.number,
                        to: pair.after.number,
                      })}
                    </p>
                    <LineDiff before={pair.before.body} after={pair.after.body} />
                  </>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
