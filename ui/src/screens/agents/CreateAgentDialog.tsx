import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { createAgent, getListAgentsQueryKey } from "../../api/generated/identity/identity";
import { isShepherdError, mutationErrorMessage, validationErrors } from "../../api/problem";
import { Button } from "../../components/Button";
import { CopyButton } from "../../components/CopyButton";
import { Dialog } from "../../components/Dialog";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { invalidateList } from "../../lib/paging";
import styles from "./AgentsScreen.module.css";

/**
 * Issues an agent token. The token lives only in this dialog's mutation state, which closing
 * clears; it never reaches the query cache or storage.
 */
export function CreateAgentDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [label, setLabel] = useState("");
  const [errors, setErrors] = useState<Record<string, string>>({});

  // No Idempotency-Key: credential issuance is never replayed, so a failure is never retried.
  const create = useMutation({
    mutationFn: (name: string) => createAgent({ label: name }),
    gcTime: 0,
    meta: { silent: true },
    onSuccess: () => void invalidateList(queryClient, getListAgentsQueryKey()),
    onError: (error) =>
      setErrors(
        isShepherdError(error) && error.status === 422
          ? validationErrors(error)
          : { _form: mutationErrorMessage(error) },
      ),
  });

  const handleClose = () => {
    create.reset();
    setLabel("");
    setErrors({});
    onClose();
  };

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setErrors({});
    create.mutate(label.trim());
  };

  const issued = create.data;

  return (
    <Dialog
      open={open}
      title={issued ? t("agent.create.issuedTitle") : t("agent.create.title")}
      busy={create.isPending}
      onClose={handleClose}
    >
      {issued ? (
        <>
          <p className={styles.warning}>{t("agent.create.once", { label: issued.actor.label })}</p>
          <div className={styles.token}>
            <code className={styles.tokenValue} aria-label={t("agent.create.tokenLabel")}>
              {issued.token}
            </code>
            <CopyButton value={issued.token} label={t("agent.create.copy")} />
          </div>
          <div className={styles.dialogActions}>
            <Button variant="primary" onClick={handleClose}>
              {t("agent.create.done")}
            </Button>
          </div>
        </>
      ) : (
        <form onSubmit={handleSubmit} noValidate>
          <FormField
            label={t("agent.create.labelLabel")}
            hint={t("agent.create.labelHint")}
            error={errors.label}
          >
            {(props) => (
              <input
                {...props}
                type="text"
                className={inputStyles.input}
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                autoComplete="off"
              />
            )}
          </FormField>
          {errors._form ? (
            <p role="alert" className={styles.error}>
              {errors._form}
            </p>
          ) : null}
          <div className={styles.dialogActions}>
            <Button onClick={handleClose}>{t("common.action.cancel")}</Button>
            <Button
              type="submit"
              variant="primary"
              busy={create.isPending}
              disabled={!label.trim()}
            >
              {t("agent.create.submit")}
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
