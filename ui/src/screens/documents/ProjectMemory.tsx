import { useId } from "react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetDocumentRevision, useListDocuments } from "../../api/generated/documents/documents";
import { LinkButton } from "../../components/LinkButton";
import { ErrorState, LoadingState } from "../../components/states";
import { documentPath, newDocumentPath } from "./owner";
import { ProjectMemoryChanges } from "./ProjectMemoryChanges";
import { RevisionView } from "./RevisionView";
import styles from "./ProjectMemory.module.css";

/** The project's pinned memory document, its latest revision and the diff between revisions. */
export function ProjectMemory({ projectId, memory }: { projectId: string; memory: boolean }) {
  const { t } = useTranslation();
  const headingId = useId();
  const documents = useListDocuments(projectId, {
    owner_kind: "project",
    owner_id: projectId,
    kind: "memory",
    limit: 1,
  });
  const doc = documents.data?.items[0];
  const latest = useGetDocumentRevision(projectId, doc?.latest_revision_id ?? "", {
    query: { enabled: Boolean(doc) },
  });

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <div className={styles.header}>
        <h3 id={headingId} className={styles.title}>
          {t("knowledge.memory.title")}
        </h3>
        {doc ? (
          <LinkButton to={`/projects/${projectId}/documents/${doc.id}/edit`}>
            {t("document.detail.newRevision")}
          </LinkButton>
        ) : null}
      </div>
      {memory ? null : <p className={styles.note}>{t("knowledge.memory.off")}</p>}
      {documents.isPending ? (
        <LoadingState />
      ) : !documents.data ? (
        <ErrorState error={documents.error} onRetry={() => void documents.refetch()} />
      ) : !doc ? (
        <>
          <p className={styles.empty}>{t("knowledge.memory.empty")}</p>
          <LinkButton to={newDocumentPath(projectId, "project", projectId, "memory")}>
            {t("knowledge.memory.create")}
          </LinkButton>
        </>
      ) : latest.isPending ? (
        <LoadingState />
      ) : !latest.data ? (
        <ErrorState error={latest.error} onRetry={() => void latest.refetch()} />
      ) : (
        <>
          <p className={styles.memoryTitle}>
            <Link to={documentPath(projectId, doc.id)}>{doc.title}</Link>
          </p>
          <RevisionView revision={latest.data} />
          <ProjectMemoryChanges projectId={projectId} doc={doc} latest={latest.data} />
        </>
      )}
    </section>
  );
}
