import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { shepherdFetch } from "../../api/client";
import type { ImportResult } from "../../api/generated/model/importResult";
import { getImportProjectUrl } from "../../api/generated/portability/portability";
import { getListProjectsQueryKey } from "../../api/generated/projects/projects";
import { isShepherdError, mutationErrorMessage } from "../../api/problem";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { FormField } from "../../components/FormField";
import { newIdempotencyKey } from "../../lib/idempotency";
import { invalidateList } from "../../lib/paging";
import styles from "./ProjectDialog.module.css";

interface Upload {
  file: File;
  /** One per chosen file: a retry of the same file replays instead of importing twice. */
  key: string;
}

const EXPLAINED: Record<number, string> = {
  408: "project.import.timeout",
  409: "project.import.conflict",
  413: "project.import.tooLarge",
  507: "project.import.storageFull",
};

function ImportError({ error }: { error: unknown }) {
  const { t } = useTranslation();
  if (!isShepherdError(error)) return <p role="alert">{mutationErrorMessage(error)}</p>;
  if (error.status === 422 && error.errors?.length) {
    return (
      <div role="alert" className={styles.formError}>
        <p>{t("project.import.invalid")}</p>
        <ul className={styles.problems}>
          {error.errors.map((problem, i) => (
            <li key={i}>
              <code>{problem.field || "/"}</code> {problem.message}
            </li>
          ))}
        </ul>
      </div>
    );
  }
  const key = EXPLAINED[error.status];
  return (
    <p role="alert" className={styles.formError}>
      {key ? t(key) : mutationErrorMessage(error)}
    </p>
  );
}

export function ImportProjectDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [upload, setUpload] = useState<Upload | null>(null);

  const importing = useMutation<ImportResult, unknown, Upload>({
    mutationFn: ({ file, key }) =>
      shepherdFetch<ImportResult>(getImportProjectUrl(), {
        method: "POST",
        // The browser streams the file as is; it is never read into memory here.
        body: file,
        headers: { "Content-Type": "application/json", "Idempotency-Key": key },
      }),
    meta: { silent: true },
    onSuccess: () => void invalidateList(queryClient, getListProjectsQueryKey()),
  });

  const handleClose = () => {
    setUpload(null);
    importing.reset();
    onClose();
  };

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (upload) importing.mutate(upload);
  };

  return (
    <Dialog
      open={open}
      title={t("project.import.title")}
      busy={importing.isPending}
      onClose={handleClose}
    >
      {importing.data ? (
        <div role="status">
          <p className={styles.intro}>{t("project.import.done")}</p>
          <Link to={`/projects/${importing.data.project_id}`} onClick={handleClose}>
            {t("project.import.open")}
          </Link>
        </div>
      ) : (
        <form onSubmit={handleSubmit} noValidate>
          <p className={styles.intro}>{t("project.import.description")}</p>
          <FormField label={t("project.import.fileLabel")}>
            {(props) => (
              <input
                {...props}
                type="file"
                accept=".json,application/json"
                disabled={importing.isPending}
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  importing.reset();
                  setUpload(file ? { file, key: newIdempotencyKey() } : null);
                }}
              />
            )}
          </FormField>
          {importing.isError ? <ImportError error={importing.error} /> : null}
          <div className={styles.dialogActions}>
            <Button onClick={handleClose} disabled={importing.isPending}>
              {t("common.action.cancel")}
            </Button>
            <Button type="submit" variant="primary" busy={importing.isPending} disabled={!upload}>
              {t("project.import.submit")}
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
