import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import type { Claim } from "../api/generated/model/claim";
import type { Eligibility } from "../api/generated/model/eligibility";
import type { GateReason } from "../api/generated/model/gateReason";
import { useActorLabels } from "../lib/actors";
import { formatDateTime } from "../lib/format";
import styles from "./EligibilityPanel.module.css";

/** Gate reason codes that reference an epic. */
const epicReasonCodes = new Set([
  "epic_proposal_required",
  "epic_block",
  "epic_prerequisite",
  "runs_last",
]);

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
  kind: "task" | "epic";
  /** The active claim, tasks only: the headline names who holds it. */
  claim?: Claim;
  /** Inside a side-panel card: no box of its own and no visible heading. */
  bare?: boolean;
}

export function EligibilityPanel({
  eligibility,
  projectId,
  subjectId,
  kind,
  claim,
  bare = false,
}: EligibilityPanelProps) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();

  const headline = claim
    ? t("eligibility.task.claimed", {
        actor: actorLabel(claim.actor_id),
        phase: t(`eligibility.phase.${claim.phase}`),
        time: formatDateTime(claim.expires_at),
      })
    : kind === "task"
      ? taskHeadline(eligibility, t)
      : epicHeadline(eligibility, t);

  // The headline already names the claim, so its reason would repeat it.
  const reasons = claim
    ? eligibility.reasons.filter((reason) => reason.code !== "claimed")
    : eligibility.reasons;

  return (
    <section className={bare ? undefined : styles.panel} aria-label={t("eligibility.panel.title")}>
      {bare ? null : <h3 className={styles.title}>{t("eligibility.panel.title")}</h3>}
      <p className={styles.headline}>{headline}</p>
      {reasons.length > 0 ? (
        <ul className={styles.reasons} aria-label={t("eligibility.panel.blocked")}>
          {reasons.map((reason, i) => {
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
      ) : null}
    </section>
  );
}

function taskHeadline(eligibility: Eligibility, t: (key: string) => string): string {
  const sentences: string[] = [];
  if (eligibility.can_plan) sentences.push(t("eligibility.task.canPlan"));
  if (eligibility.can_execute) sentences.push(t("eligibility.task.canExecute"));
  if (eligibility.can_review) sentences.push(t("eligibility.task.canReview"));
  if (sentences.length === 0) sentences.push(t("eligibility.task.none"));
  return sentences.join(" ");
}

function epicHeadline(eligibility: Eligibility, t: (key: string) => string): string {
  if (eligibility.can_execute) return t("eligibility.epic.canExecute");
  if (eligibility.can_plan) return t("eligibility.epic.canPlan");
  return t("eligibility.epic.none");
}
