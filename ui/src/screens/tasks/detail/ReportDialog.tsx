import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import type { ReportInput } from "../../../api/generated/model/reportInput";
import type { ReportInputOutcome } from "../../../api/generated/model/reportInputOutcome";
import { Button } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { FormField } from "../../../components/FormField";
import inputStyles from "../../../components/Input.module.css";
import styles from "../../../components/ConfirmDialog.module.css";

interface ReportDialogProps {
  outcome: ReportInputOutcome;
  busy: boolean;
  errors: Record<string, string>;
  onSubmit: (input: ReportInput) => void;
  onCancel: () => void;
}

export function ReportDialog({ outcome, busy, errors, onSubmit, onCancel }: ReportDialogProps) {
  const { t } = useTranslation();
  const [summary, setSummary] = useState("");
  const [failureReason, setFailureReason] = useState("");
  const failed = outcome === "failed";
  const ready = summary.trim() !== "" && (!failed || failureReason.trim() !== "");

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (!ready) return;
    onSubmit({
      outcome,
      summary: summary.trim(),
      ...(failed && { failure_reason: failureReason.trim() }),
      // Output documents and links attach once documents land (step 019).
      document_revision_ids: [],
      links: [],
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
          ) : null}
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
