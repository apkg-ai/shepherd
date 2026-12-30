import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { TaskType } from "../../api/generated/model/taskType";
import type { TaskTypePatch } from "../../api/generated/model/taskTypePatch";
import {
  getListTaskTypesQueryKey,
  updateTaskType,
} from "../../api/generated/task-types/task-types";
import { isShepherdError, mutationErrorMessage, validationErrors } from "../../api/problem";
import { ArchivedBadge } from "../../components/ArchivedBadge";
import { Button } from "../../components/Button";
import { CheckboxField } from "../../components/CheckboxField";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import badgeStyles from "../../components/StatusBadge.module.css";
import { useIntentKeys } from "../../lib/idempotency";
import { invalidateList } from "../../lib/paging";
import styles from "./ProjectSettingsScreen.module.css";

type Intent = "rename" | "archive" | "pullRequest" | "runsLast";

export function TaskTypeRow({
  projectId,
  type,
  readOnly,
}: {
  projectId: string;
  type: TaskType;
  readOnly: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const intents = useIntentKeys();
  const [label, setLabel] = useState<string | null>(null);
  const [confirmArchive, setConfirmArchive] = useState(false);
  const [error, setError] = useState<string>();

  const update = useMutation({
    mutationFn: ({ patch, intent }: { patch: TaskTypePatch; intent: Intent }) =>
      updateTaskType(projectId, type.id, patch, {
        headers: { "If-Match": `"${type.revision}"`, "Idempotency-Key": intents.keyFor(intent) },
      }),
    meta: { silent: true },
    onSuccess: (_updated, { intent }) => {
      intents.complete(intent);
      setLabel(null);
      setConfirmArchive(false);
      setError(undefined);
      void invalidateList(queryClient, getListTaskTypesQueryKey(projectId));
    },
    onError: (failure, { intent }) => {
      if (isShepherdError(failure) && failure.status === 412) {
        intents.complete(intent);
        void invalidateList(queryClient, getListTaskTypesQueryKey(projectId));
        setError(t("settings.types.changed"));
      } else if (isShepherdError(failure) && failure.status === 422) {
        intents.complete(intent);
        setError(Object.values(validationErrors(failure))[0]);
      } else {
        setError(mutationErrorMessage(failure));
      }
    },
  });

  const rename = (event: FormEvent) => {
    event.preventDefault();
    if (label?.trim()) update.mutate({ patch: { label: label.trim() }, intent: "rename" });
  };
  const editable = !readOnly && !type.archived;

  return (
    <li className={styles.type}>
      {label === null ? (
        <>
          <span className={styles.typeLabel}>{type.label}</span>
          <code>{type.key}</code>
          {type.builtin ? (
            <span className={badgeStyles.badge}>{t("settings.types.builtin")}</span>
          ) : null}
          {!editable && type.runs_last ? (
            <span className={badgeStyles.badge}>{t("settings.types.runsLast")}</span>
          ) : null}
          {type.archived ? <ArchivedBadge /> : null}
          {editable ? (
            <CheckboxField
              label={t("settings.types.pullRequestLabel")}
              checked={type.requires_pull_request}
              disabled={update.isPending}
              onChange={(checked) =>
                update.mutate({ patch: { requires_pull_request: checked }, intent: "pullRequest" })
              }
            />
          ) : null}
          {editable ? (
            <CheckboxField
              label={t("settings.types.runsLastLabel")}
              checked={type.runs_last}
              disabled={update.isPending}
              onChange={(checked) =>
                update.mutate({ patch: { runs_last: checked }, intent: "runsLast" })
              }
            />
          ) : null}
          {editable ? (
            <span className={styles.typeActions}>
              <Button
                variant="ghost"
                aria-label={t("settings.types.renameLabel", { label: type.label, key: type.key })}
                disabled={update.isPending}
                onClick={() => setLabel(type.label)}
              >
                {t("settings.types.rename")}
              </Button>
              <Button
                variant="ghost"
                aria-label={t("settings.types.archiveLabel", { label: type.label, key: type.key })}
                disabled={update.isPending}
                onClick={() => setConfirmArchive(true)}
              >
                {t("settings.types.archive")}
              </Button>
            </span>
          ) : null}
        </>
      ) : (
        <form className={styles.inlineForm} onSubmit={rename} noValidate>
          <FormField label={t("settings.types.renameField", { key: type.key })}>
            {(props) => (
              <input
                {...props}
                type="text"
                className={inputStyles.input}
                value={label}
                onChange={(e) => setLabel(e.target.value)}
              />
            )}
          </FormField>
          <Button type="submit" variant="primary" busy={update.isPending} disabled={!label.trim()}>
            {t("settings.types.save")}
          </Button>
          <Button onClick={() => setLabel(null)} disabled={update.isPending}>
            {t("common.action.cancel")}
          </Button>
        </form>
      )}
      {error ? (
        <p role="alert" className={styles.error}>
          {error}
        </p>
      ) : null}
      <ConfirmDialog
        open={confirmArchive}
        title={t("settings.types.archiveTitle", { label: type.label })}
        confirmLabel={t("settings.types.archive")}
        busy={update.isPending}
        onConfirm={() => update.mutate({ patch: { archived: true }, intent: "archive" })}
        onCancel={() => setConfirmArchive(false)}
      >
        <p>{t("settings.types.archiveDescription")}</p>
      </ConfirmDialog>
    </li>
  );
}
