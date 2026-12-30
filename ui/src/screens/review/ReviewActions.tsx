import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  getGetSubmissionQueryKey,
  getListSubmissionReviewsQueryKey,
  getListSubmissionsQueryKey,
  reviewSubmission,
  withdrawSubmission,
} from "../../api/generated/reviews/reviews";
import { getListEpicLearningsQueryKey } from "../../api/generated/sessions/sessions";
import { getGetTaskQueryKey } from "../../api/generated/tasks/tasks";
import type { Submission } from "../../api/generated/model/submission";
import type { Task } from "../../api/generated/model/task";
import { errorSlug, isShepherdError } from "../../api/problem";
import { Button } from "../../components/Button";
import { ReasonDialog } from "../../components/ReasonDialog";
import { useIntentKeys } from "../../lib/idempotency";
import { invalidateList } from "../../lib/paging";
import styles from "./ReviewActions.module.css";

type Intent = "approve" | "reject" | "withdraw";

// Gate reasons that explain why this owner cannot decide, most specific first.
const BLOCKERS = [
  ["reviewer_policy", "review.blocked.reviewerPolicy"],
  ["producer_cannot_review", "review.blocked.producer"],
  ["claimed", "review.blocked.claimed"],
  ["wrong_phase", "review.blocked.wrongPhase"],
] as const;

/** Why the owner cannot decide this pending submission, from the task's own gate reasons. */
function blockerKey(task: Task, submission: Submission): string {
  const codes = new Set(
    task.eligibility.reasons
      .filter((reason) => reason.code === "claimed" || reason.resource_id === submission.id)
      .map((reason) => reason.code),
  );
  return BLOCKERS.find(([code]) => codes.has(code))?.[1] ?? "review.blocked.other";
}

export function ReviewActions({
  projectId,
  submission,
  task,
}: {
  projectId: string;
  submission: Submission;
  task: Task;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const intents = useIntentKeys();
  const [open, setOpen] = useState<Intent | null>(null);
  const [error, setError] = useState<string>();
  const canDecide = task.eligibility.allowed_actions.includes("reviewSubmission");

  const refresh = () => {
    void queryClient.invalidateQueries({
      queryKey: getGetSubmissionQueryKey(projectId, submission.id),
    });
    void invalidateList(queryClient, getListSubmissionReviewsQueryKey(projectId, submission.id));
    void invalidateList(queryClient, getListSubmissionsQueryKey(projectId));
    void queryClient.invalidateQueries({ queryKey: getGetTaskQueryKey(projectId, task.id) });
    // An accepted work submission adds its learnings to the epic's list.
    void invalidateList(queryClient, getListEpicLearningsQueryKey(projectId, task.epic_id));
  };

  const describe = (failure: unknown) => {
    if (!isShepherdError(failure)) return t("common.error.unexpected");
    const slug = errorSlug(failure);
    if (failure.status === 412) return t("review.detail.changed");
    if (slug === "submission_superseded") return t("review.detail.superseded");
    if (failure.status === 403 || slug === "reviewer_policy") return t("review.detail.forbidden");
    return failure.detail ?? failure.title;
  };

  const command = useMutation({
    mutationFn: ({ intent, reason }: { intent: Intent; reason: string }): Promise<unknown> => {
      const request = {
        headers: {
          "If-Match": `"${submission.revision}"`,
          "Idempotency-Key": intents.keyFor(intent),
        },
      };
      return intent === "withdraw"
        ? withdrawSubmission(projectId, submission.id, { reason }, request)
        : reviewSubmission(projectId, submission.id, { decision: intent, reason }, request);
    },
    meta: { silent: true },
    onSuccess: (_, { intent }) => {
      intents.complete(intent);
      setOpen(null);
      refresh();
    },
    onError: (failure, { intent }) => {
      // A stale revision is a new intent once the page shows the current state.
      if (isShepherdError(failure) && failure.status === 412) {
        intents.complete(intent);
        refresh();
      }
      setError(describe(failure));
    },
  });

  const start = (intent: Intent) => {
    setError(undefined);
    setOpen(intent);
  };
  const dialog = (intent: Intent) => ({
    open: open === intent,
    busy: command.isPending,
    error: open === intent ? error : undefined,
    onSubmit: (reason: string) => command.mutate({ intent, reason }),
    onCancel: () => setOpen(null),
  });

  return (
    <div className={styles.actions}>
      {canDecide ? null : <p className={styles.blocked}>{t(blockerKey(task, submission))}</p>}
      <div className={styles.buttons}>
        {canDecide ? (
          <>
            <Button variant="primary" onClick={() => start("approve")}>
              {t("review.action.approve")}
            </Button>
            <Button onClick={() => start("reject")}>{t("review.action.reject")}</Button>
          </>
        ) : null}
        <Button variant="danger" onClick={() => start("withdraw")}>
          {t("review.action.withdraw")}
        </Button>
      </div>

      <ReasonDialog
        {...dialog("approve")}
        title={t("review.action.approveTitle")}
        label={t("review.action.approveLabel")}
        submitLabel={t("review.action.approve")}
        optional
      />
      <ReasonDialog
        {...dialog("reject")}
        title={t("review.action.rejectTitle")}
        label={t("review.action.rejectLabel")}
        submitLabel={t("review.action.reject")}
      >
        <p>{t("review.action.rejectHint")}</p>
      </ReasonDialog>
      <ReasonDialog
        {...dialog("withdraw")}
        title={t("review.action.withdrawTitle")}
        submitLabel={t("review.action.withdraw")}
      >
        <p>{t("review.action.withdrawHint")}</p>
      </ReasonDialog>
    </div>
  );
}
