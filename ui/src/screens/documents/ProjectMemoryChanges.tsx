import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useListDocumentRevisionsInfinite } from "../../api/generated/documents/documents";
import type { Document } from "../../api/generated/model/document";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { LoadMore } from "../../components/LoadMore";
import { ErrorState, LoadingState } from "../../components/states";
import { formatDateTime } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { LineDiff } from "../review/LineDiff";
import styles from "./ProjectMemory.module.css";

/** The memory's earlier revisions compared with the latest, as a line diff. */
export function ProjectMemoryChanges({
  projectId,
  doc,
  latest,
}: {
  projectId: string;
  doc: Document;
  latest: DocumentRevision;
}) {
  const { t } = useTranslation();
  // A single revision has nothing to compare, so its list is never requested.
  const revisions = useListDocumentRevisionsInfinite(projectId, doc.id, undefined, {
    query: { ...cursorPaging, enabled: doc.revision >= 2 },
  });
  // A newer revision written by another client meanwhile is not this page's base.
  const earlier = loadedItems(revisions.data).filter((revision) => revision.number < latest.number);
  const [baseId, setBaseId] = useState<string | null>(null);
  const base = earlier.find((revision) => revision.id === baseId) ?? earlier[0];

  return (
    <div className={styles.changes}>
      <h4 className={styles.changesTitle}>{t("knowledge.memory.changes")}</h4>
      {doc.revision < 2 ? (
        <p className={styles.note}>{t("knowledge.memory.noChanges")}</p>
      ) : revisions.isPending ? (
        <LoadingState />
      ) : !revisions.data ? (
        <ErrorState error={revisions.error} onRetry={() => void revisions.refetch()} />
      ) : !base ? (
        <p className={styles.note}>{t("knowledge.memory.noChanges")}</p>
      ) : (
        <>
          <FormField label={t("knowledge.memory.compareLabel")}>
            {(props) => (
              <select
                {...props}
                className={inputStyles.select}
                value={base.id}
                onChange={(event) => setBaseId(event.target.value)}
              >
                {earlier.map((revision) => (
                  <option key={revision.id} value={revision.id}>
                    {t("document.detail.revisionOption", {
                      number: revision.number,
                      date: formatDateTime(revision.created_at),
                    })}
                  </option>
                ))}
              </select>
            )}
          </FormField>
          <LoadMore
            hasNextPage={revisions.hasNextPage}
            isFetchingNextPage={revisions.isFetchingNextPage}
            onLoadMore={() => void revisions.fetchNextPage()}
            error={revisions.isFetchNextPageError ? revisions.error : undefined}
          />
          <p className={styles.caption}>
            {t("knowledge.memory.range", { from: base.number, to: latest.number })}
          </p>
          <LineDiff before={base.body} after={latest.body} />
        </>
      )}
    </div>
  );
}
