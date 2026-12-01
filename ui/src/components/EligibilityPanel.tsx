import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { Eligibility } from "../api/generated/model/eligibility";
import type { GateReason } from "../api/generated/model/gateReason";
import styles from "./EligibilityPanel.module.css";

/** Gate reason codes that reference an epic. */
const epicReasonCodes = new Set(["epic_proposal_required", "epic_block", "epic_prerequisite"]);

/** Gate reason codes that reference a task; `claimed` names a claim, which has no page. */
const taskReasonCodes = new Set(["task_prerequisite"]);

/** Gate reason codes that reference the pending submission (or the task itself when none is pending). */
const submissionReasonCodes = new Set([
  "plan_review_required",
  "work_review_required",
  "wrong_phase",
  "reviewer_policy",
  "producer_cannot_review",
]);

function resourceLink(
  projectId: string,
  reason: GateReason,
  subjectId: string | undefined,
): string | undefined {
  if (reason.resource_id === subjectId) return undefined;
  if (submissionReasonCodes.has(reason.code)) {
    return `/projects/${projectId}/submissions/${reason.resource_id}`;
  }
  if (epicReasonCodes.has(reason.code)) {
    return `/projects/${projectId}/epics/${reason.resource_id}`;
  }
  if (taskReasonCodes.has(reason.code)) {
    return `/projects/${projectId}/tasks/${reason.resource_id}`;
  }
  return undefined;
}

interface EligibilityPanelProps {
  eligibility: Eligibility;
  projectId: string;
  /** The entity this panel describes; reasons pointing back at it are not linked. */
  subjectId?: string;
}

export function EligibilityPanel({ eligibility, projectId, subjectId }: EligibilityPanelProps) {
  const { t } = useTranslation();

  return (
    <section className={styles.panel} aria-label={t("eligibility.panel.title")}>
      <h3 className={styles.title}>{t("eligibility.panel.title")}</h3>
      <div className={styles.flags}>
        <Flag active={eligibility.can_plan} label={t("eligibility.panel.canPlan")} />
        <Flag active={eligibility.can_execute} label={t("eligibility.panel.canExecute")} />
        <Flag active={eligibility.can_review} label={t("eligibility.panel.canReview")} />
      </div>
      {eligibility.reasons.length > 0 ? (
        <ul className={styles.reasons} aria-label={t("eligibility.panel.blocked")}>
          {eligibility.reasons.map((reason, i) => {
            const link = resourceLink(projectId, reason, subjectId);
            return (
              <li key={`${reason.code}-${reason.resource_id}-${i}`} className={styles.reason}>
                {link ? (
                  <Link to={link} className={styles.reasonLink}>
                    {reason.message}
                  </Link>
                ) : (
                  reason.message
                )}
              </li>
            );
          })}
        </ul>
      ) : (
        <p className={styles.noReasons}>{t("eligibility.panel.noReasons")}</p>
      )}
    </section>
  );
}

function Flag({ active, label }: { active: boolean; label: string }) {
  const { t } = useTranslation();
  return (
    <span className={styles.flag} data-active={active}>
      <span className={styles.flagDot} aria-hidden="true" />
      {label}: {active ? t("eligibility.panel.yes") : t("eligibility.panel.no")}
    </span>
  );
}
