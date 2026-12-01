import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import { useListDocuments } from "../../../api/generated/documents/documents";
import type { Document } from "../../../api/generated/model/document";
import type { Task } from "../../../api/generated/model/task";
import { DocumentKindBadge } from "../../../components/DocumentKindBadge";
import { ErrorState, LoadingState } from "../../../components/states";
import { newDocumentPath } from "../../documents/owner";
import { useSelectedPlan } from "./useSelectedPlan";
import styles from "./ReportAttachments.module.css";

const isExecuteOutput = (document: Document) =>
  document.kind === "finding" || document.kind === "handoff";

export interface OutputSelection {
  revisionIds: ReadonlySet<string>;
  /** At least one checked document is a finding or handoff. */
  hasOutput: boolean;
}

/** A successful plan report cites the selected plan revision; there is nothing to choose. */
export function PlanAttachment({ projectId, task }: { projectId: string; task: Task }) {
  const { t } = useTranslation();
  const { selectedId, revision, document } = useSelectedPlan(projectId, task);

  if (!selectedId) {
    return (
      <p className={styles.missing} role="alert">
        {t("task.report.noPlan")}
      </p>
    );
  }
  if (revision.isError) return <ErrorState error={revision.error} />;
  if (!revision.data || !document.data) return <LoadingState />;
  return (
    <p className={styles.cited}>
      {t("task.report.citesPlan", { title: document.data.title, number: revision.data.number })}
    </p>
  );
}

/** Task documents to cite from an execute report; at least one finding or handoff is required. */
export function OutputChecklist({
  projectId,
  taskId,
  selected,
  onChange,
}: {
  projectId: string;
  taskId: string;
  selected: OutputSelection;
  onChange: (selection: OutputSelection) => void;
}) {
  const { t } = useTranslation();
  const documents = useListDocuments(projectId, {
    owner_kind: "task",
    owner_id: taskId,
    limit: 200,
  });

  if (documents.isPending) return <LoadingState />;
  if (documents.isError) return <ErrorState error={documents.error} />;
  const items = documents.data.items;
  if (!items.some(isExecuteOutput)) {
    return (
      <p className={styles.missing} role="alert">
        {t("task.report.noOutputs")}{" "}
        <Link to={newDocumentPath(projectId, "task", taskId, "finding")}>
          {t("task.report.writeFinding")}
        </Link>
      </p>
    );
  }

  const toggle = (revisionId: string, checked: boolean) => {
    const next = new Set(selected.revisionIds);
    if (checked) next.add(revisionId);
    else next.delete(revisionId);
    const hasOutput = items.some(
      (document) => isExecuteOutput(document) && next.has(document.latest_revision_id),
    );
    onChange({ revisionIds: next, hasOutput });
  };

  return (
    <fieldset className={styles.fieldset}>
      <legend className={styles.legend}>{t("task.report.outputsLegend")}</legend>
      <p className={styles.hint}>{t("task.report.outputsHint")}</p>
      <ul className={styles.list}>
        {items.map((document) => (
          <li key={document.id}>
            <label className={styles.option}>
              <input
                type="checkbox"
                checked={selected.revisionIds.has(document.latest_revision_id)}
                onChange={(event) => toggle(document.latest_revision_id, event.target.checked)}
              />
              <span>
                {t("task.report.outputLabel", {
                  title: document.title,
                  number: document.revision,
                })}
              </span>
              <DocumentKindBadge kind={document.kind} />
            </label>
          </li>
        ))}
      </ul>
    </fieldset>
  );
}
