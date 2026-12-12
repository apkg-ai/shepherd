import type { UseQueryResult } from "@tanstack/react-query";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import type { Document } from "../../../api/generated/model/document";
import type { Task } from "../../../api/generated/model/task";
import { DocumentKindBadge } from "../../../components/DocumentKindBadge";
import { ErrorState, LoadingState } from "../../../components/states";
import { newDocumentPath } from "../../documents/owner";
import { isExecuteOutput } from "./taskOutputs";
import { useSelectedPlan } from "./useSelectedPlan";
import styles from "./ReportAttachments.module.css";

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
  if (revision.isLoadingError) {
    return <ErrorState error={revision.error} onRetry={() => void revision.refetch()} />;
  }
  if (document.isLoadingError) {
    return <ErrorState error={document.error} onRetry={() => void document.refetch()} />;
  }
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
  outputs,
  checked,
  onToggle,
}: {
  projectId: string;
  taskId: string;
  outputs: UseQueryResult<Document[]>;
  checked: ReadonlySet<string>;
  onToggle: (documentId: string, checked: boolean) => void;
}) {
  const { t } = useTranslation();

  if (outputs.isError && !outputs.data) {
    return <ErrorState error={outputs.error} onRetry={() => void outputs.refetch()} />;
  }
  if (!outputs.data) return <LoadingState />;
  const items = outputs.data;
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
                checked={checked.has(document.id)}
                onChange={(event) => onToggle(document.id, event.target.checked)}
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
