import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { TaskTypeCreate } from "../../api/generated/model/taskTypeCreate";
import {
  createTaskType,
  getListTaskTypesQueryKey,
} from "../../api/generated/task-types/task-types";
import { CreateTaskTypeBody } from "../../api/generated/zod/task-types/task-types.zod";
import { isShepherdError, mutationErrorMessage, validationErrors } from "../../api/problem";
import { Button } from "../../components/Button";
import { CheckboxField } from "../../components/CheckboxField";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { zodFieldErrors } from "../../lib/forms";
import { useIntentKeys } from "../../lib/idempotency";
import { invalidateList } from "../../lib/paging";
import styles from "./ProjectSettingsScreen.module.css";

const FIELD_MESSAGES: Record<string, string> = {
  key: "settings.types.keyFormat",
  label: "settings.types.labelLength",
};

export function CreateTaskTypeForm({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const intents = useIntentKeys();
  const [key, setKey] = useState("");
  const [label, setLabel] = useState("");
  const [requiresPullRequest, setRequiresPullRequest] = useState(false);
  const [runsLast, setRunsLast] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});

  const create = useMutation({
    mutationFn: (body: TaskTypeCreate) =>
      createTaskType(projectId, body, { headers: { "Idempotency-Key": intents.keyFor("create") } }),
    meta: { silent: true },
    onSuccess: () => {
      intents.complete("create");
      setKey("");
      setLabel("");
      setRequiresPullRequest(false);
      setRunsLast(false);
      void invalidateList(queryClient, getListTaskTypesQueryKey(projectId));
    },
    onError: (error) => {
      if (isShepherdError(error) && error.status === 422) {
        intents.complete("create");
        setErrors(validationErrors(error));
      } else {
        setErrors({ _form: mutationErrorMessage(error) });
      }
    },
  });

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    const parsed = CreateTaskTypeBody.safeParse({
      key: key.trim(),
      label: label.trim(),
      requires_pull_request: requiresPullRequest,
      runs_last: runsLast,
    });
    if (!parsed.success) {
      const fields = Object.keys(zodFieldErrors(parsed.error));
      setErrors(Object.fromEntries(fields.map((field) => [field, t(FIELD_MESSAGES[field]!)])));
      return;
    }
    setErrors({});
    create.mutate(parsed.data);
  };

  return (
    <form onSubmit={handleSubmit} noValidate aria-label={t("settings.types.createLabel")}>
      <div className={styles.inlineForm}>
        <FormField label={t("settings.types.keyLabel")} error={errors.key}>
          {(props) => (
            <input
              {...props}
              type="text"
              className={inputStyles.mono}
              value={key}
              onChange={(e) => setKey(e.target.value)}
              spellCheck={false}
              autoComplete="off"
            />
          )}
        </FormField>
        <FormField label={t("settings.types.labelLabel")} error={errors.label}>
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
        <CheckboxField
          label={t("settings.types.pullRequestLabel")}
          checked={requiresPullRequest}
          onChange={setRequiresPullRequest}
        />
        <CheckboxField
          label={t("settings.types.runsLastLabel")}
          checked={runsLast}
          onChange={setRunsLast}
        />
        <Button type="submit" busy={create.isPending} disabled={!key.trim() || !label.trim()}>
          {t("settings.types.create")}
        </Button>
      </div>
      {errors._form ? (
        <p role="alert" className={styles.error}>
          {errors._form}
        </p>
      ) : null}
    </form>
  );
}
