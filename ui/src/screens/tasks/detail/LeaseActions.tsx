import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { releaseClaim, renewClaim } from "../../../api/generated/claims/claims";
import { reportClaim } from "../../../api/generated/sessions/sessions";
import { getGetTaskQueryKey } from "../../../api/generated/tasks/tasks";
import { getListSubmissionsQueryKey } from "../../../api/generated/reviews/reviews";
import { getListTaskSessionsQueryKey } from "../../../api/generated/sessions/sessions";
import type { ReportInput } from "../../../api/generated/model/reportInput";
import type { ReportInputOutcome } from "../../../api/generated/model/reportInputOutcome";
import { errorSlug, isShepherdError, validationErrors } from "../../../api/problem";
import { Button } from "../../../components/Button";
import { formatDateTime } from "../../../lib/format";
import { useIntentKeys } from "../../../lib/idempotency";
import { useLease, type Lease } from "../../../lib/leases";
import { invalidateList } from "../../../lib/paging";
import { ReportDialog } from "./ReportDialog";
import styles from "./TaskActions.module.css";

interface LeaseActionsProps {
  projectId: string;
  taskId: string;
  lease: Lease;
}

export function LeaseActions({ projectId, taskId, lease }: LeaseActionsProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { hold, drop } = useLease(taskId);
  const [reporting, setReporting] = useState<ReportInputOutcome | null>(null);
  const [reportErrors, setReportErrors] = useState<Record<string, string>>({});
  const [recorded, setRecorded] = useState(false);

  const intents = useIntentKeys();

  const leaseHeaders = (intent: string) => ({
    headers: { "X-Lease-Token": lease.token, "Idempotency-Key": intents.keyFor(intent) },
  });
  const end = () => {
    drop();
    void queryClient.invalidateQueries({ queryKey: getGetTaskQueryKey(projectId, taskId) });
  };
  // A rejected token means the claim already ended: expired, swept or released elsewhere.
  const endIfInvalid = (error: unknown) => {
    if (isShepherdError(error) && errorSlug(error) === "lease_invalid") end();
  };

  const renew = useMutation({
    mutationFn: () => renewClaim(projectId, lease.claimId, {}, leaseHeaders("renew")),
    onSuccess: (claim) => {
      intents.complete("renew");
      hold({ ...lease, expiresAt: claim.expires_at });
    },
    onError: endIfInvalid,
  });
  const release = useMutation({
    mutationFn: () => releaseClaim(projectId, lease.claimId, {}, leaseHeaders("release")),
    onSuccess: end,
    onError: endIfInvalid,
  });
  const refreshReports = () => {
    void invalidateList(queryClient, getListSubmissionsQueryKey(projectId));
    void invalidateList(queryClient, getListTaskSessionsQueryKey(projectId, taskId));
  };
  const report = useMutation({
    mutationFn: (input: ReportInput) =>
      reportClaim(projectId, lease.claimId, input, leaseHeaders("report")),
    meta: { silent: true },
    onSuccess: () => {
      setReporting(null);
      end();
      refreshReports();
    },
    onError: (error) => {
      // The daemon keeps only committed results: an earlier report under this key
      // is recorded and ended the claim. Explain it; never resend with a new key.
      if (isShepherdError(error) && errorSlug(error) === "idempotency_conflict") {
        setRecorded(true);
        void queryClient.invalidateQueries({ queryKey: getGetTaskQueryKey(projectId, taskId) });
        refreshReports();
        setReportErrors({ _form: t("task.report.alreadyRecorded") });
        return;
      }
      endIfInvalid(error);
      setReportErrors(
        isShepherdError(error) && error.status === 422
          ? validationErrors(error)
          : {
              _form: isShepherdError(error)
                ? (error.detail ?? error.title)
                : t("common.error.unexpected"),
            },
      );
    },
  });

  const pending = renew.isPending || release.isPending || report.isPending;
  const openReport = (outcome: ReportInputOutcome) => {
    setReportErrors({});
    setReporting(outcome);
  };

  return (
    <>
      <p className={styles.lease}>
        {t(lease.phase === "plan" ? "task.lease.heldPlan" : "task.lease.heldExecute", {
          time: formatDateTime(lease.expiresAt),
        })}
      </p>
      <div className={styles.actions}>
        <Button busy={renew.isPending} disabled={pending} onClick={() => renew.mutate()}>
          {t("task.action.renew")}
        </Button>
        <Button busy={release.isPending} disabled={pending} onClick={() => release.mutate()}>
          {t("task.action.release")}
        </Button>
        <Button variant="primary" disabled={pending} onClick={() => openReport("succeeded")}>
          {t("task.action.reportSuccess")}
        </Button>
        <Button variant="danger" disabled={pending} onClick={() => openReport("failed")}>
          {t("task.action.reportFailure")}
        </Button>
      </div>
      {reporting ? (
        <ReportDialog
          projectId={projectId}
          taskId={taskId}
          phase={lease.phase}
          outcome={reporting}
          busy={report.isPending}
          errors={reportErrors}
          onSubmit={(input) => report.mutate(input)}
          onCancel={() => {
            setReporting(null);
            if (recorded) end();
          }}
        />
      ) : null}
    </>
  );
}
