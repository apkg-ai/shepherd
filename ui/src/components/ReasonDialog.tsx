import { useState, type FormEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { FormField } from "./FormField";
import inputStyles from "./Input.module.css";
import styles from "./ConfirmDialog.module.css";

interface ReasonDialogProps {
  open: boolean;
  title: string;
  busy?: boolean;
  /** Field label; defaults to the generic reason label. */
  label?: string;
  submitLabel?: string;
  /** Allow submitting an empty reason (an optional note). */
  optional?: boolean;
  /** Explanation above the field. */
  children?: ReactNode;
  /** Inline failure message; the reason stays for a retry. */
  error?: string;
  onSubmit: (reason: string) => void;
  onCancel: () => void;
}

const MAX_REASON = 2000;

export function ReasonDialog({
  open,
  title,
  busy = false,
  label,
  submitLabel,
  optional = false,
  children,
  error,
  onSubmit,
  onCancel,
}: ReasonDialogProps) {
  const { t } = useTranslation();
  const [reason, setReason] = useState("");
  const ready = optional || reason.trim() !== "";

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    // Keep the text on failure so the user can retry without retyping;
    // success unmounts the dialog from the parent.
    if (ready && !busy) {
      onSubmit(reason.trim());
    }
  };

  const handleClose = () => {
    setReason("");
    onCancel();
  };

  return (
    <Dialog open={open} title={title} busy={busy} onClose={handleClose}>
      <form onSubmit={handleSubmit}>
        <div className={styles.body}>
          {children}
          <FormField label={label ?? t("reason.dialog.label")}>
            {(props) => (
              <textarea
                {...props}
                className={inputStyles.textarea}
                value={reason}
                onChange={(e) => setReason(e.target.value)}
                placeholder={optional ? undefined : t("reason.dialog.placeholder")}
                rows={3}
                maxLength={MAX_REASON}
                required={!optional}
              />
            )}
          </FormField>
          {error ? <p role="alert">{error}</p> : null}
        </div>
        <div className={styles.actions}>
          <Button type="button" disabled={busy} onClick={handleClose}>
            {t("common.action.cancel")}
          </Button>
          <Button type="submit" variant="primary" busy={busy} disabled={!ready}>
            {submitLabel ?? t("reason.dialog.submit")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
