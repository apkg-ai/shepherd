import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../../api/generated/projects/projects";
import { useGetTask } from "../../../api/generated/tasks/tasks";
import type { ReportInput } from "../../../api/generated/model/reportInput";
import type { ReportInputOutcome } from "../../../api/generated/model/reportInputOutcome";
import { Button } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { FormField } from "../../../components/FormField";
import inputStyles from "../../../components/Input.module.css";
import styles from "../../../components/ConfirmDialog.module.css";
import type { Lease } from "../../../lib/leases";
import { charCount, isSafeLink, LINKS_MAX, parseLinks } from "../../documents/draft";
import { ErrorState, LoadingState } from "../../../components/states";
import { LearningsField, LEARNINGS_MAX } from "./LearningsField";
import { OutputChecklist, PlanAttachment } from "./ReportAttachments";
import { citedOutputs, useTaskOutputs } from "./taskOutputs";

interface ReportDialogProps {
  projectId: string;
  taskId: string;
  phase: Lease["phase"];
  outcome: ReportInputOutcome;
  busy: boolean;
  errors: Record<string, string>;
  onSubmit: (input: ReportInput) => void;
  onCancel: () => void;
}

export function ReportDialog({
  projectId,
  taskId,
  phase,
  outcome,
  busy,
  errors,
  onSubmit,
  onCancel,
}: ReportDialogProps) {
  const { t } = useTranslation();
  const task = useGetTask(projectId, taskId);
  const project = useGetProject(projectId);
  const [summary, setSummary] = useState("");
  const [failureReason, setFailureReason] = useState("");
  const [learnings, setLearnings] = useState("");
  const [learningsError, setLearningsError] = useState<string>();
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [linksText, setLinksText] = useState("");
  const [linkError, setLinkError] = useState<string>();
  const [pullRequestUrl, setPullRequestUrl] = useState("");
  const [pullRequestError, setPullRequestError] = useState<string>();
  const failed = outcome === "failed";
  const executed = !failed && phase === "execute";
  // A draft typed while memory was on is kept and sent even if memory turns off mid-report.
  const showLearnings =
    executed && (project.data?.settings.memory === true || learnings.trim() !== "");
  const outputs = useTaskOutputs(projectId, taskId, !failed && phase === "execute");
  const cited = citedOutputs(outputs.data, checked);
  const selectedPlan = task.data?.selected_plan_revision_ids[0];
  const attachmentsReady = failed || (phase === "plan" ? Boolean(selectedPlan) : cited.hasOutput);

  const toggle = (documentId: string, on: boolean) => {
    const next = new Set(checked);
    if (on) next.add(documentId);
    else next.delete(documentId);
    setChecked(next);
  };
  const ready =
    summary.trim() !== "" && (!failed || failureReason.trim() !== "") && attachmentsReady;

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (!ready) return;
    const links = parseLinks(linksText);
    const unsafe = links.find((link) => !isSafeLink(link));
    if (links.length > LINKS_MAX || unsafe) {
      setLinkError(
        unsafe
          ? t("document.editor.linkUnsafe", { link: unsafe })
          : t("document.editor.tooManyLinks", { max: LINKS_MAX }),
      );
      return;
    }
    setLinkError(undefined);
    const pullRequest = executed ? pullRequestUrl.trim() : "";
    if (pullRequest && !isSafeLink(pullRequest)) {
      setPullRequestError(t("document.editor.linkUnsafe", { link: pullRequest }));
      return;
    }
    setPullRequestError(undefined);
    const trimmedLearnings = learnings.trim();
    setLearningsError(undefined);
    if (showLearnings && charCount(trimmedLearnings) > LEARNINGS_MAX) {
      setLearningsError(t("task.report.learningsTooLong", { max: LEARNINGS_MAX }));
      return;
    }
    onSubmit({
      outcome,
      summary: summary.trim(),
      ...(failed && { failure_reason: failureReason.trim() }),
      document_revision_ids: failed ? [] : phase === "plan" ? [selectedPlan!] : cited.revisionIds,
      links,
      ...(pullRequest && { pull_request_url: pullRequest }),
      ...(showLearnings && trimmedLearnings !== "" && { learnings: trimmedLearnings }),
    });
  };

  return (
    <Dialog
      open
      title={failed ? t("task.action.reportFailure") : t("task.action.reportSuccess")}
      busy={busy}
      onClose={onCancel}
    >
      <form onSubmit={handleSubmit}>
        <div className={styles.body}>
          <FormField label={t("task.report.summaryLabel")} error={errors.summary}>
            {(props) => (
              <textarea
                {...props}
                className={inputStyles.textarea}
                value={summary}
                onChange={(e) => setSummary(e.target.value)}
                rows={3}
                required
              />
            )}
          </FormField>
          {failed ? (
            <FormField label={t("task.report.failureReasonLabel")} error={errors.failure_reason}>
              {(props) => (
                <textarea
                  {...props}
                  className={inputStyles.textarea}
                  value={failureReason}
                  onChange={(e) => setFailureReason(e.target.value)}
                  rows={3}
                  required
                />
              )}
            </FormField>
          ) : phase === "plan" ? (
            task.data ? (
              <PlanAttachment projectId={projectId} task={task.data} />
            ) : task.isLoadingError ? (
              <ErrorState error={task.error} onRetry={() => void task.refetch()} />
            ) : (
              <LoadingState />
            )
          ) : phase === "execute" ? (
            <OutputChecklist
              projectId={projectId}
              taskId={taskId}
              outputs={outputs}
              checked={checked}
              onToggle={toggle}
            />
          ) : null}
          {errors.document_revision_ids ? <p role="alert">{errors.document_revision_ids}</p> : null}
          {executed ? (
            <FormField
              label={t("task.report.pullRequestLabel")}
              error={pullRequestError ?? errors.pull_request_url}
              hint={t("task.report.pullRequestHint")}
            >
              {(props) => (
                <input
                  {...props}
                  type="url"
                  className={`${inputStyles.input} ${inputStyles.mono}`}
                  value={pullRequestUrl}
                  onChange={(e) => setPullRequestUrl(e.target.value)}
                />
              )}
            </FormField>
          ) : null}
          {showLearnings ? (
            <LearningsField
              value={learnings}
              onChange={setLearnings}
              error={learningsError ?? errors.learnings}
            />
          ) : null}
          <FormField
            label={t("task.report.linksLabel")}
            error={linkError ?? errors.links}
            hint={t("document.editor.linksHint", { max: LINKS_MAX })}
          >
            {(props) => (
              <textarea
                {...props}
                className={`${inputStyles.textarea} ${inputStyles.mono}`}
                value={linksText}
                onChange={(e) => setLinksText(e.target.value)}
                rows={2}
              />
            )}
          </FormField>
          {errors._form ? <p role="alert">{errors._form}</p> : null}
        </div>
        <div className={styles.actions}>
          <Button type="button" disabled={busy} onClick={onCancel}>
            {t("common.action.cancel")}
          </Button>
          <Button type="submit" variant="primary" busy={busy} disabled={!ready}>
            {t("task.report.submit")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
