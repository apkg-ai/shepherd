import { useId } from "react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetDocument, useGetDocumentRevision } from "../../api/generated/documents/documents";
import {
  getListTaskSessionsQueryKey,
  listTaskSessions,
} from "../../api/generated/sessions/sessions";
import type { Submission } from "../../api/generated/model/submission";
import { DocumentKindBadge } from "../../components/DocumentKindBadge";
import { ErrorState, LoadingState } from "../../components/states";
import { safeHref } from "../../lib/safeHref";
import { useAllPages } from "../../lib/paging";
import { documentPath } from "../documents/owner";
import { RevisionView } from "../documents/RevisionView";
import styles from "./SubmittedContent.module.css";

/** One cited revision exactly as submitted: never the document's latest. */
function CitedRevision({ projectId, revisionId }: { projectId: string; revisionId: string }) {
  const { t } = useTranslation();
  const revision = useGetDocumentRevision(projectId, revisionId);
  const document = useGetDocument(projectId, revision.data?.document_id ?? "", {
    query: { enabled: Boolean(revision.data) },
  });

  if (revision.isLoadingError) {
    return (
      <li>
        <ErrorState error={revision.error} onRetry={() => void revision.refetch()} />
      </li>
    );
  }
  if (document.isLoadingError) {
    return (
      <li>
        <ErrorState error={document.error} onRetry={() => void document.refetch()} />
      </li>
    );
  }
  if (!revision.data || !document.data) {
    return (
      <li>
        <LoadingState />
      </li>
    );
  }
  return (
    <li>
      <div className={styles.citedHeader}>
        <h4 className={styles.citedTitle}>{document.data.title}</h4>
        <DocumentKindBadge kind={document.data.kind} />
        <Link to={documentPath(projectId, document.data.id, revision.data.id)}>
          {t("review.detail.openRevision", { number: revision.data.number })}
        </Link>
      </div>
      <RevisionView revision={revision.data} />
    </li>
  );
}

/** The producer's report: its summary and links, from the session the submission came from. */
function ReportSummary({ projectId, submission }: { projectId: string; submission: Submission }) {
  const { t } = useTranslation();
  const sessions = useAllPages(
    getListTaskSessionsQueryKey(projectId, submission.task_id),
    (cursor, signal) =>
      listTaskSessions(projectId, submission.task_id, { cursor, limit: 200 }, { signal }),
  );
  const session = sessions.data?.find((candidate) => candidate.id === submission.session_id);

  if (sessions.isPending) return <LoadingState />;
  if (sessions.isLoadingError) {
    return <ErrorState error={sessions.error} onRetry={() => void sessions.refetch()} />;
  }
  if (!session) return <p className={styles.muted}>{t("review.detail.noSummary")}</p>;
  return (
    <div className={styles.summary}>
      <p className={styles.summaryText}>{session.summary}</p>
      {session.links.length > 0 ? (
        <ul className={styles.links}>
          {session.links.map((link, i) => {
            const href = safeHref(link);
            return (
              <li key={i}>
                {href ? (
                  <a href={href} target="_blank" rel="noopener noreferrer">
                    {link} <span className="sr-only">{t("markdown.render.newTab")}</span>
                  </a>
                ) : (
                  link
                )}
              </li>
            );
          })}
        </ul>
      ) : null}
    </div>
  );
}

/** What the producer handed in: the report and each cited document revision. */
export function SubmittedContent({
  projectId,
  submission,
}: {
  projectId: string;
  submission: Submission;
}) {
  const { t } = useTranslation();
  const reportId = useId();
  const documentsId = useId();

  return (
    <>
      <section className={styles.section} aria-labelledby={reportId}>
        <h3 id={reportId} className={styles.title}>
          {t("review.detail.report")}
        </h3>
        <ReportSummary projectId={projectId} submission={submission} />
      </section>
      <section className={styles.section} aria-labelledby={documentsId}>
        <h3 id={documentsId} className={styles.title}>
          {t("review.detail.documents")}
        </h3>
        {submission.document_revision_ids.length === 0 ? (
          <p className={styles.muted}>{t("review.detail.noDocuments")}</p>
        ) : (
          <ul className={styles.citedList}>
            {submission.document_revision_ids.map((id) => (
              <CitedRevision key={id} projectId={projectId} revisionId={id} />
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
