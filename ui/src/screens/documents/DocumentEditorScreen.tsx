import { useState } from "react";
import { useParams, useSearchParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { useGetDocument, useGetDocumentRevision } from "../../api/generated/documents/documents";
import type { DocumentKind } from "../../api/generated/model/documentKind";
import type { DocumentOwnerKind } from "../../api/generated/model/documentOwnerKind";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { LinkButton } from "../../components/LinkButton";
import { PageHeader } from "../../components/PageHeader";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { DocumentForm } from "./DocumentForm";
import { DOCUMENT_KINDS, OWNER_KINDS, documentPath, useDocumentOwner } from "./owner";

export function DocumentEditorScreen() {
  const { documentId } = useParams<{ documentId: string }>();
  // Keyed so moving between documents starts a fresh draft from the new one.
  return documentId ? (
    <ReviseDocument key={documentId} documentId={documentId} />
  ) : (
    <CreateDocument />
  );
}

function CreateDocument() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const [searchParams] = useSearchParams();
  const ownerKindParam = searchParams.get("owner_kind") as DocumentOwnerKind | null;
  const ownerKind =
    ownerKindParam && OWNER_KINDS.includes(ownerKindParam) ? ownerKindParam : undefined;
  const ownerId = searchParams.get("owner_id") ?? undefined;
  const kindParam = searchParams.get("kind") as DocumentKind | null;
  // Memory is offered only on the project-owned path that pins it; other owners keep the fallback.
  const kind =
    kindParam &&
    (DOCUMENT_KINDS.includes(kindParam) || (kindParam === "memory" && ownerKind === "project"))
      ? kindParam
      : undefined;

  const project = useGetProject(projectId!);
  const owner = useDocumentOwner(projectId!, ownerKind, ownerId);

  if (project.isPending || owner.status === "pending") return <LoadingState />;
  if (!project.data) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (owner.status === "invalid") {
    return (
      <EmptyState title={t("document.editor.invalidOwner")}>
        <LinkButton to={`/projects/${projectId}`}>{t("document.editor.backToProject")}</LinkButton>
      </EmptyState>
    );
  }
  if (owner.status === "error") {
    return <ErrorState error={owner.error} onRetry={() => void owner.retry()} />;
  }

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: owner.owner.label, to: owner.owner.path },
          { label: t("document.editor.newTitle") },
        ]}
      />
      <PageHeader
        title={t("document.editor.newTitle")}
        description={t("document.editor.newDescription", { owner: owner.owner.label })}
      />
      <DocumentForm
        projectId={projectId!}
        target={{ mode: "create", ownerKind: ownerKind!, ownerId: ownerId! }}
        initial={{ title: "", kind: kind ?? "note", body: "", links: [] }}
        kindFixed={Boolean(kind)}
        backPath={owner.owner.path}
      />
    </>
  );
}

function ReviseDocument({ documentId }: { documentId: string }) {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  const document = useGetDocument(projectId!, documentId);
  // The draft starts from the revision first loaded; a newer one (a refetch or
  // a 412 re-read) must not swap the form out from under the author.
  const [baseId, setBaseId] = useState<string | null>(null);
  if (baseId === null && document.data) setBaseId(document.data.latest_revision_id);
  const latest = useGetDocumentRevision(projectId!, baseId ?? "", {
    query: { enabled: baseId !== null },
  });
  const owner = useDocumentOwner(projectId!, document.data?.owner_kind, document.data?.owner_id);

  // Only a query with nothing cached replaces the page: a failed background
  // refetch must not unmount the form and lose the draft.
  if (document.isError && !document.data) {
    return <ErrorState error={document.error} onRetry={() => void document.refetch()} />;
  }
  if (project.isError && !project.data) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (latest.isError && !latest.data) {
    return <ErrorState error={latest.error} onRetry={() => void latest.refetch()} />;
  }
  if (!project.data || !document.data || !latest.data) return <LoadingState />;

  const doc = document.data;
  const detailPath = documentPath(projectId!, documentId);

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          ...(owner.status === "ready" ? [{ label: owner.owner.label, to: owner.owner.path }] : []),
          { label: doc.title, to: detailPath },
          { label: t("document.editor.reviseCrumb") },
        ]}
      />
      <PageHeader
        title={t("document.editor.reviseTitle", { title: doc.title })}
        description={t("document.editor.reviseDescription", { number: latest.data.number })}
      />
      <DocumentForm
        projectId={projectId!}
        target={{ mode: "revise", documentId, revision: latest.data.number }}
        initial={{
          title: doc.title,
          kind: doc.kind,
          body: latest.data.body,
          links: latest.data.links,
        }}
        kindFixed
        backPath={detailPath}
      />
    </>
  );
}
