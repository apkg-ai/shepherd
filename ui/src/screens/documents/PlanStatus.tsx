import { useTranslation } from "react-i18next";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import type { Task } from "../../api/generated/model/task";
import badgeStyles from "../../components/StatusBadge.module.css";
import { SelectPlanButton } from "./SelectPlanButton";
import styles from "./PlanStatus.module.css";

/** Where a revision of a task's plan document stands: selected, accepted, or selectable. */
export function PlanStatus({
  projectId,
  task,
  revision,
}: {
  projectId: string;
  task: Task;
  revision: DocumentRevision;
}) {
  const { t } = useTranslation();
  const selected = task.selected_plan_revision_ids[0] === revision.id;
  const accepted = selected && task.accepted_plan_submission_ids.length > 0;

  if (selected) {
    return (
      <p className={styles.status}>
        <span className={badgeStyles.badge} data-status="active">
          {t("document.plan.selected")}
        </span>
        {accepted ? (
          <span className={badgeStyles.badge} data-status="done">
            {t("document.plan.accepted")}
          </span>
        ) : null}
      </p>
    );
  }
  if (!task.eligibility.allowed_actions.includes("selectTaskPlan")) return null;
  return (
    <div className={styles.status}>
      <SelectPlanButton
        projectId={projectId}
        task={task}
        revisionId={revision.id}
        label={t("document.plan.use", { number: revision.number })}
      />
    </div>
  );
}
