import { useId } from "react";
import { useTranslation } from "react-i18next";
import { useListDocumentsInfinite } from "../../api/generated/documents/documents";
import type { DocumentKind } from "../../api/generated/model/documentKind";
import type { DocumentOwnerKind } from "../../api/generated/model/documentOwnerKind";
import { Card, CardGrid } from "../../components/CardGrid";
import { DocumentKindBadge } from "../../components/DocumentKindBadge";
import { LinkButton } from "../../components/LinkButton";
import { LoadMore } from "../../components/LoadMore";
import { ErrorState, LoadingState } from "../../components/states";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { documentPath, newDocumentPath } from "./owner";
import styles from "./DocumentsSection.module.css";

export function DocumentsSection({
  projectId,
  ownerKind,
  ownerId,
  kind,
  hideKind,
  heading,
}: {
  projectId: string;
  ownerKind: DocumentOwnerKind;
  ownerId: string;
  kind?: DocumentKind;
  /** Loaded items of this kind are left out, shown by a dedicated panel instead. */
  hideKind?: DocumentKind;
  heading: string;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const documents = useListDocumentsInfinite(
    projectId,
    { owner_kind: ownerKind, owner_id: ownerId, ...(kind && { kind }) },
    { query: cursorPaging },
  );
  const items = loadedItems(documents.data).filter((document) => document.kind !== hideKind);

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <div className={styles.header}>
        <h3 id={headingId} className={styles.title}>
          {heading}
        </h3>
        <LinkButton to={newDocumentPath(projectId, ownerKind, ownerId, kind)}>
          {t("document.section.new")}
        </LinkButton>
      </div>
      {documents.isPending ? (
        <LoadingState />
      ) : !documents.data ? (
        <ErrorState error={documents.error} onRetry={() => void documents.refetch()} />
      ) : items.length === 0 ? (
        <p className={styles.empty}>{t("document.section.empty")}</p>
      ) : (
        <>
          <CardGrid>
            {items.map((document) => (
              <Card
                key={document.id}
                to={documentPath(projectId, document.id)}
                title={document.title}
                tags={<DocumentKindBadge kind={document.kind} />}
                meta={t("document.section.meta", {
                  revision: document.revision,
                  date: formatDateTime(document.updated_at),
                })}
              />
            ))}
          </CardGrid>
          <LoadMore
            hasNextPage={documents.hasNextPage}
            isFetchingNextPage={documents.isFetchingNextPage}
            onLoadMore={() => void documents.fetchNextPage()}
            error={documents.isFetchNextPageError ? documents.error : undefined}
          />
        </>
      )}
    </section>
  );
}
