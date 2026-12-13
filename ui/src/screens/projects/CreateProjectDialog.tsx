import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { createProject, getListProjectsQueryKey } from "../../api/generated/projects/projects";
import type { Project } from "../../api/generated/model/project";
import { isShepherdError, validationErrors, errorSlug } from "../../api/problem";
import { newIdempotencyKey } from "../../lib/idempotency";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { invalidateList } from "../../lib/paging";
import styles from "./ProjectDialog.module.css";

export function CreateProjectDialog({
  open,
  onClose,
  onCreated,
}: {
  open: boolean;
  onClose: () => void;
  onCreated: (id: string) => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [idempotencyKey, setIdempotencyKey] = useState(newIdempotencyKey);

  const create = useMutation<Project, unknown, { name: string; description?: string }>({
    mutationFn: (vars) =>
      createProject(vars, {
        headers: { "Idempotency-Key": idempotencyKey },
      }),
    meta: { silent: true },
    onSuccess: (data) => {
      void invalidateList(queryClient, getListProjectsQueryKey());
      resetForm();
      onClose();
      onCreated(data.id);
    },
    onError: (error) => {
      if (isShepherdError(error) && error.status === 422) {
        // The payload must change, so the next attempt needs a fresh key; other
        // failures reuse it so the server can replay a committed request.
        setIdempotencyKey(newIdempotencyKey());
        setErrors(validationErrors(error));
      } else if (
        isShepherdError(error) &&
        error.status === 409 &&
        errorSlug(error) === "idempotency_conflict"
      ) {
        // The REST contract: refetch and explain; do not repeat with a new key.
        void invalidateList(queryClient, getListProjectsQueryKey());
        setErrors({ _form: error.detail ?? error.title });
      } else {
        setErrors({ _form: isShepherdError(error) ? error.title : t("common.error.unexpected") });
      }
    },
  });

  const resetForm = () => {
    setName("");
    setDescription("");
    setErrors({});
    setIdempotencyKey(newIdempotencyKey());
  };

  const handleClose = () => {
    resetForm();
    onClose();
  };

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setErrors({});
    create.mutate({ name: name.trim(), description: description.trim() || undefined });
  };

  return (
    <Dialog open={open} title={t("project.form.createTitle")} onClose={handleClose}>
      <form onSubmit={handleSubmit} noValidate>
        <FormField label={t("project.form.nameLabel")} error={errors.name}>
          {(props) => (
            <input
              {...props}
              type="text"
              className={inputStyles.input}
              value={name}
              onChange={(e) => setName(e.target.value)}
              required
            />
          )}
        </FormField>
        <FormField label={t("project.form.descriptionLabel")} error={errors.description}>
          {(props) => (
            <textarea
              {...props}
              className={inputStyles.textarea}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              rows={3}
            />
          )}
        </FormField>
        {errors._form ? <p className={styles.formError}>{errors._form}</p> : null}
        <div className={styles.dialogActions}>
          <Button onClick={handleClose}>{t("common.action.cancel")}</Button>
          <Button type="submit" variant="primary" busy={create.isPending} disabled={!name.trim()}>
            {t("project.form.createSubmit")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
