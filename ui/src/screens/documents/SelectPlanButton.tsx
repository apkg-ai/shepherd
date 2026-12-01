import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { selectTaskPlan } from "../../api/generated/documents/documents";
import { getGetTaskQueryKey } from "../../api/generated/tasks/tasks";
import type { Task } from "../../api/generated/model/task";
import { errorSlug, isShepherdError } from "../../api/problem";
import { Button } from "../../components/Button";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { useIntentKeys } from "../../lib/idempotency";
import styles from "./SelectPlanButton.module.css";

/** Selecting another plan returns the task to planning and clears its acceptance. */
const undoesProgress = (task: Task) =>
  task.phase !== "planning" || task.accepted_plan_submission_ids.length > 0;

export function SelectPlanButton({
  projectId,
  task,
  revisionId,
  label,
}: {
  projectId: string;
  task: Task;
  revisionId: string;
  label: string;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const intents = useIntentKeys();
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const taskKey = getGetTaskQueryKey(projectId, task.id);

  const select = useMutation({
    mutationFn: () =>
      selectTaskPlan(
        projectId,
        task.id,
        { document_revision_id: revisionId },
        {
          headers: {
            "If-Match": `"${task.revision}"`,
            "Idempotency-Key": intents.keyFor(revisionId),
          },
        },
      ),
    meta: { silent: true },
    onSuccess: (updated) => {
      intents.complete(revisionId);
      setConfirming(false);
      queryClient.setQueryData(taskKey, updated);
      void queryClient.invalidateQueries({ queryKey: taskKey });
    },
    onError: (failure) => {
      setConfirming(false);
      if (!isShepherdError(failure)) {
        setError(t("common.error.unexpected"));
        return;
      }
      if (failure.status === 412) {
        intents.complete(revisionId);
        void queryClient.invalidateQueries({ queryKey: taskKey });
        setError(t("document.plan.stale"));
      } else if (errorSlug(failure) === "active_work") {
        setError(t("document.plan.locked"));
      } else {
        setError(failure.detail ?? failure.title);
      }
    },
  });

  const start = () => {
    setError(null);
    if (undoesProgress(task)) setConfirming(true);
    else select.mutate();
  };

  return (
    <div className={styles.wrap}>
      <Button busy={select.isPending && !confirming} onClick={start}>
        {label}
      </Button>
      {error ? (
        <p className={styles.error} role="alert">
          {error}
        </p>
      ) : null}
      <ConfirmDialog
        open={confirming}
        title={t("document.plan.confirmTitle")}
        confirmLabel={t("document.plan.confirmAction")}
        busy={select.isPending}
        onConfirm={() => select.mutate()}
        onCancel={() => setConfirming(false)}
      >
        <p>{t("document.plan.confirmDescription")}</p>
      </ConfirmDialog>
    </div>
  );
}
