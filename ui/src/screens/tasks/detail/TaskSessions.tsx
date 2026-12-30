import { useId, useState } from "react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetDocument, useGetDocumentRevision } from "../../../api/generated/documents/documents";
import type { Session } from "../../../api/generated/model/session";
import { useListTaskSessionsInfinite } from "../../../api/generated/sessions/sessions";
import { ExternalLinks } from "../../../components/ExternalLinks";
import { LearningsBlock } from "../../../components/LearningsBlock";
import { LoadMore } from "../../../components/LoadMore";
import { PullRequestLink } from "../../../components/PullRequestLink";
import { ErrorState, LoadingState } from "../../../components/states";
import { useActorLabels } from "../../../lib/actors";
import { formatDateTime, formatDuration } from "../../../lib/format";
import { cursorPaging, loadedItems } from "../../../lib/paging";
import { documentPath } from "../../documents/owner";
import styles from "./TaskSessions.module.css";

function CitedRevision({ projectId, revisionId }: { projectId: string; revisionId: string }) {
  const { t } = useTranslation();
  const revision = useGetDocumentRevision(projectId, revisionId);
  const document = useGetDocument(projectId, revision.data?.document_id ?? "", {
    query: { enabled: Boolean(revision.data) },
  });

  if (revision.isLoadingError || document.isLoadingError) {
    return <li>{t("task.sessions.revisionUnavailable")}</li>;
  }
  if (!revision.data || !document.data) return <li>{t("common.state.loading")}</li>;
  return (
    <li>
      <Link to={documentPath(projectId, document.data.id, revision.data.id)}>
        {t("task.sessions.revision", {
          title: document.data.title,
          number: revision.data.number,
        })}
      </Link>
    </li>
  );
}

/** Revisions load only when opened: a long session list would otherwise fetch every one. */
function CitedRevisions({ projectId, ids }: { projectId: string; ids: string[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <details className={styles.cited} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{t("task.sessions.cited", { count: ids.length })}</summary>
      {open ? (
        <ul className={styles.citedList}>
          {ids.map((id) => (
            <CitedRevision key={id} projectId={projectId} revisionId={id} />
          ))}
        </ul>
      ) : null}
    </details>
  );
}

function SessionItem({ projectId, session }: { projectId: string; session: Session }) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();
  const succeeded = session.outcome === "succeeded";
  const clientSession = [session.client, session.client_session_id].filter(Boolean).join(" · ");
  return (
    <li className={styles.session} data-outcome={session.outcome}>
      <div className={styles.header}>
        <span>{t(`task.sessions.${session.phase}`)}</span>
        <span>
          <span aria-hidden="true">{succeeded ? "✓ " : "✗ "}</span>
          {t(succeeded ? "task.sessions.succeeded" : "task.sessions.failed")}
        </span>
      </div>
      <p className={styles.meta}>
        {t("task.sessions.meta", {
          actor: actorLabel(session.actor_id),
          date: formatDateTime(session.started_at),
          duration: formatDuration(session.started_at, session.ended_at),
        })}
      </p>
      {clientSession ? (
        <p className={styles.clientSession}>
          {t("task.sessions.clientSession", { value: clientSession })}
        </p>
      ) : null}
      {session.pull_request_url ? (
        <PullRequestLink url={session.pull_request_url} className={styles.summary} />
      ) : null}
      {session.summary ? <p className={styles.summary}>{session.summary}</p> : null}
      <LearningsBlock body={session.learnings} />
      {session.failure_reason ? (
        <p className={styles.failure}>
          {t("task.sessions.failureReason", { reason: session.failure_reason })}
        </p>
      ) : null}
      {session.links.length > 0 ? (
        <ExternalLinks links={session.links} className={styles.links} />
      ) : null}
      {session.document_revision_ids.length > 0 ? (
        <CitedRevisions projectId={projectId} ids={session.document_revision_ids} />
      ) : null}
    </li>
  );
}

/** Every plan and execution attempt on the task, newest first, as its agent reported it. */
export function TaskSessions({ projectId, taskId }: { projectId: string; taskId: string }) {
  const { t } = useTranslation();
  const headingId = useId();
  const sessions = useListTaskSessionsInfinite(projectId, taskId, undefined, {
    query: cursorPaging,
  });

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.title}>
        {t("task.sessions.title")}
      </h3>
      {sessions.isPending ? (
        <LoadingState />
      ) : sessions.isLoadingError ? (
        <ErrorState error={sessions.error} onRetry={() => void sessions.refetch()} />
      ) : loadedItems(sessions.data).length === 0 ? (
        <p className={styles.empty}>{t("task.sessions.empty")}</p>
      ) : (
        <>
          <ol className={styles.list}>
            {loadedItems(sessions.data).map((session) => (
              <SessionItem key={session.id} projectId={projectId} session={session} />
            ))}
          </ol>
          <LoadMore
            hasNextPage={sessions.hasNextPage}
            isFetchingNextPage={sessions.isFetchingNextPage}
            onLoadMore={() => void sessions.fetchNextPage()}
            error={sessions.isFetchNextPageError ? sessions.error : undefined}
          />
        </>
      )}
    </section>
  );
}
