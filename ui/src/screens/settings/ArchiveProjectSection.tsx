import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { Project } from "../../api/generated/model/project";
import {
  archiveProject,
  getGetProjectQueryKey,
  getListProjectsQueryKey,
} from "../../api/generated/projects/projects";
import { errorSlug, isShepherdError, mutationErrorMessage } from "../../api/problem";
import { Button } from "../../components/Button";
import { ReasonDialog } from "../../components/ReasonDialog";
import { useIntentKeys } from "../../lib/idempotency";
import { invalidateList } from "../../lib/paging";
import styles from "./ProjectSettingsScreen.module.css";

const REFUSALS: Record<string, string> = {
  invalid_state: "settings.archive.openWork",
  active_work: "settings.archive.activeWork",
};

export function ArchiveProjectSection({ project }: { project: Project }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const headingId = useId();
  const intents = useIntentKeys();
  const [open, setOpen] = useState(false);

  const archive = useMutation({
    mutationFn: (reason: string) =>
      archiveProject(
        project.id,
        { reason },
        {
          headers: {
            "If-Match": `"${project.revision}"`,
            "Idempotency-Key": intents.keyFor("archive"),
          },
        },
      ),
    meta: { silent: true },
    onSuccess: (updated) => {
      intents.complete("archive");
      queryClient.setQueryData(getGetProjectQueryKey(project.id), updated);
      void invalidateList(queryClient, getListProjectsQueryKey());
      setOpen(false);
    },
    onError: (error) => {
      if (isShepherdError(error) && error.status === 412) {
        intents.complete("archive");
        void queryClient.invalidateQueries({ queryKey: getGetProjectQueryKey(project.id) });
      }
    },
  });

  const refusal = (error: unknown) => {
    if (!isShepherdError(error)) return mutationErrorMessage(error);
    if (error.status === 412) return t("settings.archive.changed");
    const key = REFUSALS[errorSlug(error)];
    return key ? t(key) : mutationErrorMessage(error);
  };

  return (
    <section aria-labelledby={headingId} className={styles.section}>
      <h2 id={headingId} className={styles.heading}>
        {t("settings.archive.title")}
      </h2>
      <p className={styles.intro}>{t("settings.archive.description")}</p>
      <Button variant="danger" onClick={() => setOpen(true)}>
        {t("settings.archive.open")}
      </Button>
      <ReasonDialog
        open={open}
        title={t("settings.archive.dialogTitle", { name: project.name })}
        submitLabel={t("settings.archive.confirm")}
        busy={archive.isPending}
        error={archive.isError ? refusal(archive.error) : undefined}
        onSubmit={(reason) => archive.mutate(reason)}
        onCancel={() => {
          setOpen(false);
          archive.reset();
        }}
      >
        <p>{t("settings.archive.dialogDescription")}</p>
      </ReasonDialog>
    </section>
  );
}
