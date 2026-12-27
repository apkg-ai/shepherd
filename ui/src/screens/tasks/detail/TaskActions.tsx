import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { claimTask, getListClaimsQueryKey } from "../../../api/generated/claims/claims";
import {
  acceptTask,
  blockTask,
  unblockTask,
  cancelTask,
  waiveTask,
  getGetTaskQueryKey,
} from "../../../api/generated/tasks/tasks";
import type { Eligibility } from "../../../api/generated/model/eligibility";
import { useIntentKeys } from "../../../lib/idempotency";
import { useLease } from "../../../lib/leases";
import { Button } from "../../../components/Button";
import { ReasonDialog } from "../../../components/ReasonDialog";
import { LeaseActions } from "./LeaseActions";
import styles from "./TaskActions.module.css";

/**
 * Only render actions present in allowed_actions — never derive from status.
 * allowed_actions carries the REST operationIds emitted by the core
 * eligibility evaluator, so the keys must match that vocabulary exactly.
 * claimTask is phase-agnostic: the server gates it on can_plan/can_execute,
 * and the buttons split the claimed phase on those flags.
 */
const ACTION_DEFS = [
  { key: "acceptTask", i18n: "task.action.accept" },
  { key: "blockTask", i18n: "task.action.block" },
  { key: "unblockTask", i18n: "task.action.unblock" },
  { key: "cancelTask", i18n: "task.action.cancel" },
  { key: "waiveTask", i18n: "task.action.waive" },
] as const;

const CLAIM_PHASES = [
  { phase: "plan", i18n: "task.action.claimPlan" },
  { phase: "execute", i18n: "task.action.claimExecute" },
] as const;

type ReasonAction = "blockTask" | "cancelTask" | "waiveTask";
type Transition = { key: "acceptTask" | "unblockTask" } | { key: ReasonAction; reason: string };

const REASON_ACTIONS = new Set<string>(["blockTask", "cancelTask", "waiveTask"]);

interface TaskActionsProps {
  projectId: string;
  taskId: string;
  revision: number;
  eligibility: Eligibility;
}

export function TaskActions({ projectId, taskId, revision, eligibility }: TaskActionsProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { lease, hold } = useLease(taskId);
  const allowed = new Set(eligibility.allowed_actions);
  const [reasonDialog, setReasonDialog] = useState<ReasonAction | null>(null);
  const intents = useIntentKeys();

  const writeOptions = (intent: string) => ({
    headers: { "If-Match": `"${revision}"`, "Idempotency-Key": intents.keyFor(intent) },
  });
  const invalidateTask = () =>
    queryClient.invalidateQueries({ queryKey: getGetTaskQueryKey(projectId, taskId) });

  const claim = useMutation({
    mutationFn: (phase: "plan" | "execute") =>
      claimTask(projectId, taskId, { phase }, writeOptions(`claim_${phase}`)),
    onSuccess: (grant, phase) => {
      intents.complete(`claim_${phase}`);
      hold({
        claimId: grant.claim.id,
        token: grant.lease_token,
        phase,
        expiresAt: grant.claim.expires_at,
      });
    },
    onSettled: () => {
      void invalidateTask();
      void queryClient.invalidateQueries({ queryKey: getListClaimsQueryKey(projectId) });
    },
  });

  const transition = useMutation({
    mutationFn: (action: Transition) => {
      switch (action.key) {
        case "acceptTask":
          return acceptTask(projectId, taskId, {}, writeOptions(action.key));
        case "unblockTask":
          return unblockTask(projectId, taskId, {}, writeOptions(action.key));
        case "blockTask":
          return blockTask(projectId, taskId, { reason: action.reason }, writeOptions(action.key));
        case "cancelTask":
          return cancelTask(projectId, taskId, { reason: action.reason }, writeOptions(action.key));
        case "waiveTask":
          return waiveTask(projectId, taskId, { reason: action.reason }, writeOptions(action.key));
      }
    },
    onSettled: () => void invalidateTask(),
    // Keep the dialog (with its reason) open on failure for a retry.
    onSuccess: (_task, action) => {
      intents.complete(action.key);
      setReasonDialog(null);
    },
  });

  const busy = claim.isPending
    ? `claim_${claim.variables}`
    : transition.isPending
      ? transition.variables.key
      : null;

  const handleAction = (key: (typeof ACTION_DEFS)[number]["key"]) => {
    if (busy) return;
    if (REASON_ACTIONS.has(key)) setReasonDialog(key as ReasonAction);
    else transition.mutate({ key: key as "acceptTask" | "unblockTask" });
  };

  const visibleClaims = allowed.has("claimTask")
    ? CLAIM_PHASES.filter((c) =>
        c.phase === "plan" ? eligibility.can_plan : eligibility.can_execute,
      )
    : [];
  const visibleActions = ACTION_DEFS.filter((a) => allowed.has(a.key));

  if (!lease && visibleActions.length === 0 && visibleClaims.length === 0) {
    return (
      <section className={styles.panel} aria-label={t("task.action.noActions")}>
        <p className={styles.empty}>{t("task.action.noActions")}</p>
      </section>
    );
  }

  const reasonTitles: Record<ReasonAction, string> = {
    blockTask: t("task.action.blockTitle"),
    cancelTask: t("task.action.cancelTitle"),
    waiveTask: t("task.action.waiveTitle"),
  };

  return (
    <>
      <section className={styles.panel}>
        {lease ? <LeaseActions projectId={projectId} taskId={taskId} lease={lease} /> : null}
        <div className={styles.actions}>
          {visibleClaims.map((claimPhase) => (
            <Button
              key={claimPhase.phase}
              variant="secondary"
              busy={busy === `claim_${claimPhase.phase}`}
              disabled={busy !== null && busy !== `claim_${claimPhase.phase}`}
              onClick={() => !busy && claim.mutate(claimPhase.phase)}
            >
              {t(claimPhase.i18n)}
            </Button>
          ))}
          {visibleActions.map((action) => (
            <Button
              key={action.key}
              variant={
                action.key === "cancelTask" || action.key === "waiveTask" ? "danger" : "secondary"
              }
              busy={busy === action.key}
              disabled={busy !== null && busy !== action.key}
              onClick={() => handleAction(action.key)}
            >
              {t(action.i18n)}
            </Button>
          ))}
        </div>
      </section>

      {reasonDialog ? (
        <ReasonDialog
          open
          title={reasonTitles[reasonDialog]}
          busy={busy === reasonDialog}
          onSubmit={(reason) => transition.mutate({ key: reasonDialog, reason })}
          onCancel={() => setReasonDialog(null)}
        />
      ) : null}
    </>
  );
}
