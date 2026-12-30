import { type FormEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  getGetProjectQueryKey,
  getListProjectsQueryKey,
  getProject,
  updateProject,
} from "../../api/generated/projects/projects";
import type { Project } from "../../api/generated/model/project";
import type { ProjectPatch } from "../../api/generated/model/projectPatch";
import type { ProjectSettings } from "../../api/generated/model/projectSettings";
import { Button } from "../../components/Button";
import { CheckboxField } from "../../components/CheckboxField";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { ConflictView } from "../../components/ConflictView";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { ReviewPolicyField } from "../../components/ReviewPolicyField";
import { invalidateList } from "../../lib/paging";
import { useLeaveGuard } from "../../lib/useLeaveGuard";
import { useRevisionedSubmit } from "../../lib/useRevisionedSubmit";
import styles from "./ProjectSettingsScreen.module.css";

interface Draft {
  name: string;
  description: string;
  settings: ProjectSettings;
}

const draftOf = (project: Project): Draft => ({
  name: project.name,
  description: project.description,
  settings: project.settings,
});

/** Name, description and the defaults new epics and tasks start from. */
export function ProjectDefaultsForm({ project }: { project: Project }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const headingId = useId();
  const [draft, setDraft] = useState(() => draftOf(project));
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [dirty, setDirty] = useState(false);
  const [saved, setSaved] = useState(false);
  const guard = useLeaveGuard(dirty);

  const save = useRevisionedSubmit<ProjectPatch, Project, Project>({
    initialRevision: project.revision,
    revisionOf: (updated) => updated.revision,
    mutationFn: (patch, request) => updateProject(project.id, patch, request),
    loadRemote: async () => {
      const remote = await getProject(project.id);
      return { remote, revision: remote.revision };
    },
    setErrors,
    onSuccess: (updated) => {
      queryClient.setQueryData(getGetProjectQueryKey(project.id), updated);
      void invalidateList(queryClient, getListProjectsQueryKey());
      setDirty(false);
      setSaved(true);
    },
  });

  const edit = (next: Partial<Draft>) => {
    setDraft((current) => ({ ...current, ...next }));
    setDirty(true);
    setSaved(false);
  };
  const editSetting = <K extends keyof ProjectSettings>(key: K, value: ProjectSettings[K]) =>
    edit({ settings: { ...draft.settings, [key]: value } });

  const patch = (): ProjectPatch => ({
    name: draft.name.trim(),
    description: draft.description.trim(),
    settings: draft.settings,
  });

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    save.submit(patch());
  };

  const onOff = (value: boolean) => t(value ? "settings.defaults.on" : "settings.defaults.off");
  const review = (value: string) => t(`common.review.${value}`);
  const conflictFields = (remote: Project) => [
    { label: t("project.form.nameLabel"), local: draft.name, remote: remote.name },
    {
      label: t("project.form.descriptionLabel"),
      local: draft.description,
      remote: remote.description,
    },
    {
      label: t("settings.defaults.proposalGate"),
      local: onOff(draft.settings.proposal_gate),
      remote: onOff(remote.settings.proposal_gate),
    },
    {
      label: t("task.form.planningRequiredLabel"),
      local: onOff(draft.settings.planning_required),
      remote: onOff(remote.settings.planning_required),
    },
    {
      label: t("task.form.planReviewLabel"),
      local: review(draft.settings.plan_review),
      remote: review(remote.settings.plan_review),
    },
    {
      label: t("task.form.workReviewLabel"),
      local: review(draft.settings.work_review),
      remote: review(remote.settings.work_review),
    },
    {
      label: t("settings.defaults.memory"),
      local: onOff(draft.settings.memory),
      remote: onOff(remote.settings.memory),
    },
  ];
  const leaveDialog = (
    <ConfirmDialog
      open={guard.blocker.state === "blocked"}
      title={t("settings.defaults.discardTitle")}
      confirmLabel={t("settings.defaults.discardConfirm")}
      onConfirm={() => guard.blocker.proceed?.()}
      onCancel={() => guard.blocker.reset?.()}
    >
      <p>{t("settings.defaults.discardDescription")}</p>
    </ConfirmDialog>
  );

  return (
    <section aria-labelledby={headingId} className={styles.section}>
      <h2 id={headingId} className={styles.heading}>
        {t("settings.defaults.title")}
      </h2>
      {save.conflict ? (
        <>
          <p className={styles.intro}>{t("settings.defaults.conflict")}</p>
          <ConflictView
            fields={conflictFields(save.conflict.remote)}
            onRetry={() => save.saveOverConflict(patch())}
            onDiscard={() => {
              setDraft(draftOf(save.conflict!.remote));
              save.retryConflict();
              setDirty(false);
            }}
          />
        </>
      ) : (
        <form onSubmit={handleSubmit} noValidate>
          <fieldset className={styles.fieldset} disabled={project.archived || save.isPending}>
            <FormField label={t("project.form.nameLabel")} error={errors.name}>
              {(props) => (
                <input
                  {...props}
                  type="text"
                  className={inputStyles.input}
                  value={draft.name}
                  onChange={(e) => edit({ name: e.target.value })}
                  required
                />
              )}
            </FormField>
            <FormField label={t("project.form.descriptionLabel")} error={errors.description}>
              {(props) => (
                <textarea
                  {...props}
                  className={inputStyles.textarea}
                  value={draft.description}
                  onChange={(e) => edit({ description: e.target.value })}
                  rows={3}
                />
              )}
            </FormField>
            <p className={styles.note}>{t("settings.defaults.newOnly")}</p>
            <CheckboxField
              label={t("settings.defaults.proposalGate")}
              checked={draft.settings.proposal_gate}
              onChange={(checked) => editSetting("proposal_gate", checked)}
            />
            <CheckboxField
              label={t("task.form.planningRequiredLabel")}
              checked={draft.settings.planning_required}
              onChange={(checked) => editSetting("planning_required", checked)}
            />
            <div className={styles.policyGrid}>
              <ReviewPolicyField
                label={t("task.form.planReviewLabel")}
                value={draft.settings.plan_review}
                error={errors["settings.plan_review"]}
                onChange={(policy) => editSetting("plan_review", policy)}
              />
              <ReviewPolicyField
                label={t("task.form.workReviewLabel")}
                value={draft.settings.work_review}
                error={errors["settings.work_review"]}
                onChange={(policy) => editSetting("work_review", policy)}
              />
            </div>
            <CheckboxField
              label={t("settings.defaults.memory")}
              hint={t("settings.defaults.memoryHint")}
              checked={draft.settings.memory}
              onChange={(checked) => editSetting("memory", checked)}
            />
          </fieldset>
          {errors._form ? (
            <p role="alert" className={styles.error}>
              {errors._form}
            </p>
          ) : null}
          {saved ? (
            <p role="status" className={styles.saved}>
              {t("settings.defaults.saved")}
            </p>
          ) : null}
          {project.archived ? null : (
            <div className={styles.actions}>
              <Button
                type="submit"
                variant="primary"
                busy={save.isPending}
                disabled={!dirty || !draft.name.trim()}
              >
                {t("settings.defaults.save")}
              </Button>
            </div>
          )}
        </form>
      )}
      {leaveDialog}
    </section>
  );
}
