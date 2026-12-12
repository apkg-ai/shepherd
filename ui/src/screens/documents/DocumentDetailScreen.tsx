import { Link, useParams, useSearchParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import {
  useGetDocument,
  useGetDocumentRevision,
  useListDocumentRevisionsInfinite,
} from "../../api/generated/documents/documents";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { DocumentKindBadge } from "../../components/DocumentKindBadge";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { LinkButton } from "../../components/LinkButton";
import { LoadMore } from "../../components/LoadMore";
import { PageHeader } from "../../components/PageHeader";
import { ErrorState, LoadingState } from "../../components/states";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { documentPath, useDocumentOwner } from "./owner";
import { PlanStatus } from "./PlanStatus";
import { RevisionView } from "./RevisionView";
import styles from "./DocumentDetailScreen.module.css";

export function DocumentDetailScreen() {
  const { t } = useTranslation();
  const { projectId, documentId } = useParams<{ projectId: string; documentId: string }>();
  const [searchParams, setSearchParams] = useSearchParams();
  const project = useGetProject(projectId!);
  const document = useGetDocument(projectId!, documentId!);
  const revisions = useListDocumentRevisionsInfinite(projectId!, documentId!, undefined, {
    query: cursorPaging,
  });
  const selectedId = searchParams.get("revision") ?? document.data?.latest_revision_id ?? "";
  const revision = useGetDocumentRevision(projectId!, selectedId, {
    query: { enabled: Boolean(selectedId) },
  });
  const owner = useDocumentOwner(projectId!, document.data?.owner_kind, document.data?.owner_id);

  if (project.isPending || document.isPending) return <LoadingState />;
  if (document.isLoadingError) {
    return <ErrorState error={document.error} onRetry={() => void document.refetch()} />;
  }
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  const doc = document.data;
  const loaded = loadedItems(revisions.data);
  const options: DocumentRevision[] =
    revision.data && !loaded.some((r) => r.id === revision.data.id)
      ? [...loaded, revision.data].sort((a, b) => b.number - a.number)
      : loaded;

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          ...(owner.status === "ready" ? [{ label: owner.owner.label, to: owner.owner.path }] : []),
          { label: doc.title },
        ]}
      />
      <PageHeader
        title={doc.title}
        actions={
          <LinkButton to={`/projects/${projectId}/documents/${documentId}/edit`}>
            {t("document.detail.newRevision")}
          </LinkButton>
        }
      >
        <div className={styles.badges}>
          <DocumentKindBadge kind={doc.kind} />
        </div>
      </PageHeader>

      <div className={styles.selector}>
        <FormField label={t("document.detail.revisionLabel")}>
          {(props) => (
            <select
              {...props}
              className={inputStyles.select}
              value={selectedId}
              onChange={(event) => setSearchParams({ revision: event.target.value })}
            >
              {options.map((option) => (
                <option key={option.id} value={option.id}>
                  {t(
                    option.id === doc.latest_revision_id
                      ? "document.detail.revisionLatest"
                      : "document.detail.revisionOption",
                    { number: option.number, date: formatDateTime(option.created_at) },
                  )}
                </option>
              ))}
            </select>
          )}
        </FormField>
        <LoadMore
          hasNextPage={revisions.hasNextPage}
          isFetchingNextPage={revisions.isFetchingNextPage}
          onLoadMore={() => void (revisions.data ? revisions.fetchNextPage() : revisions.refetch())}
          error={revisions.isFetchNextPageError || !revisions.data ? revisions.error : undefined}
        />
      </div>

      {revision.isPending ? (
        <LoadingState />
      ) : revision.isLoadingError ? (
        <ErrorState error={revision.error} onRetry={() => void revision.refetch()} />
      ) : revision.data.document_id !== doc.id ? (
        <p className={styles.notice} role="alert">
          {t("document.detail.foreignRevision")}{" "}
          <Link to={documentPath(projectId!, doc.id)}>{t("document.detail.viewLatest")}</Link>
        </p>
      ) : (
        <>
          {revision.data.id !== doc.latest_revision_id ? (
            <p className={styles.notice}>
              {t("document.detail.olderRevision", {
                number: revision.data.number,
                latest: doc.revision,
              })}{" "}
              <Link to={documentPath(projectId!, doc.id)}>{t("document.detail.viewLatest")}</Link>
            </p>
          ) : null}
          {doc.kind === "plan" && owner.status === "ready" && owner.owner.task ? (
            <PlanStatus projectId={projectId!} task={owner.owner.task} revision={revision.data} />
          ) : null}
          <RevisionView revision={revision.data} />
        </>
      )}
    </>
  );
}
