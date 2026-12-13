import { type FormEvent, useState } from "react";
import { useNavigate, useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { getGetEpicGraphQueryKey, useGetEpic } from "../../api/generated/epics/epics";
import { useGetGoal } from "../../api/generated/goals/goals";
import {
  useGetTask,
  getTask,
  createTask,
  updateTask,
  getGetTaskQueryKey,
  getListTasksQueryKey,
} from "../../api/generated/tasks/tasks";
import type { Task } from "../../api/generated/model/task";
import { useEntityForm } from "../../lib/useEntityForm";
import { useAllTaskTypes } from "../../lib/paging";
import { Breadcrumbs, type BreadcrumbItem } from "../../components/Breadcrumbs";
import { Button } from "../../components/Button";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { ConflictView } from "../../components/ConflictView";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { LinkButton } from "../../components/LinkButton";
import { PageHeader } from "../../components/PageHeader";
import { ErrorState, LoadingState } from "../../components/states";
import { TaskSettingsFields, type TaskSettings } from "./TaskSettingsFields";
import styles from "./TaskFormScreen.module.css";

export function TaskFormScreen() {
  const { t } = useTranslation();
  const { projectId, epicId, taskId } = useParams<{
    projectId: string;
    epicId: string;
    taskId: string;
  }>();
  const isEdit = Boolean(taskId);

  const project = useGetProject(projectId!);
  const task = useGetTask(projectId!, taskId!, { query: { enabled: isEdit } });

  // In edit mode, get epicId from the task; in create mode, from the URL
  const resolvedEpicId = isEdit && task.data ? task.data.epic_id : epicId;
  const epic = useGetEpic(projectId!, resolvedEpicId!, {
    query: { enabled: Boolean(resolvedEpicId) },
  });
  const goal = useGetGoal(projectId!, epic.data?.goal_id ?? "", {
    query: { enabled: Boolean(epic.data?.goal_id) },
  });
  const taskTypes = useAllTaskTypes(projectId!);

  // Failures first, in dependency order: a failed parent leaves its dependents disabled.
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }
  if (isEdit && task.isLoadingError) {
    return <ErrorState error={task.error} onRetry={() => void task.refetch()} />;
  }
  if (epic.isLoadingError) {
    return <ErrorState error={epic.error} onRetry={() => void epic.refetch()} />;
  }
  if (goal.isLoadingError) {
    return <ErrorState error={goal.error} onRetry={() => void goal.refetch()} />;
  }
  if (taskTypes.isLoadingError) {
    return <ErrorState error={taskTypes.error} onRetry={() => void taskTypes.refetch()} />;
  }
  if (
    project.isPending ||
    (isEdit && task.isPending) ||
    epic.isPending ||
    goal.isPending ||
    taskTypes.isPending
  ) {
    return <LoadingState />;
  }

  const activeTypes = taskTypes.data.filter((tt) => !tt.archived);
  // The list query excludes archived types, so an edited task's current type
  // can be missing from the options; keep it selectable so the select shows
  // the stored value instead of rendering blank.
  const currentTypeKey = isEdit ? task.data?.type_key : undefined;
  const typeOptions =
    currentTypeKey !== undefined && !activeTypes.some((tt) => tt.key === currentTypeKey)
      ? [
          {
            key: currentTypeKey,
            label: taskTypes.data.find((tt) => tt.key === currentTypeKey)?.label ?? currentTypeKey,
          },
          ...activeTypes,
        ]
      : activeTypes;

  const breadcrumbItems: BreadcrumbItem[] = isEdit
    ? [
        { label: t("common.nav.projects"), to: "/" },
        { label: project.data.name, to: `/projects/${projectId}` },
        { label: goal.data!.title, to: `/projects/${projectId}/goals/${goal.data!.id}` },
        { label: epic.data!.title, to: `/projects/${projectId}/epics/${epic.data!.id}` },
        { label: task.data!.title, to: `/projects/${projectId}/tasks/${taskId}` },
        { label: t("task.form.editTitle") },
      ]
    : [
        { label: t("common.nav.projects"), to: "/" },
        { label: project.data.name, to: `/projects/${projectId}` },
        { label: goal.data!.title, to: `/projects/${projectId}/goals/${goal.data!.id}` },
        { label: epic.data!.title, to: `/projects/${projectId}/epics/${resolvedEpicId}` },
        { label: t("task.form.newTitle") },
      ];

  return (
    <TaskForm
      projectId={projectId!}
      epicId={resolvedEpicId!}
      taskId={taskId}
      isEdit={isEdit}
      breadcrumbItems={breadcrumbItems}
      initialTitle={isEdit ? task.data!.title : ""}
      initialDescription={isEdit ? task.data!.description : ""}
      initialRevision={isEdit ? task.data!.revision : 0}
      initialSettings={{
        type_key: isEdit ? task.data!.type_key : (typeOptions[0]?.key ?? ""),
        planning_required: (isEdit ? task.data! : project.data.settings).planning_required,
        plan_review: (isEdit ? task.data! : project.data.settings).plan_review,
        work_review: (isEdit ? task.data! : project.data.settings).work_review,
      }}
      taskTypes={typeOptions}
      key={`${projectId}:${taskId ?? "new"}`}
    />
  );
}

function TaskForm({
  projectId,
  epicId,
  taskId,
  isEdit,
  breadcrumbItems,
  initialTitle,
  initialDescription,
  initialRevision,
  initialSettings,
  taskTypes,
}: {
  projectId: string;
  epicId: string;
  taskId?: string;
  isEdit: boolean;
  breadcrumbItems: BreadcrumbItem[];
  initialTitle: string;
  initialDescription: string;
  initialRevision: number;
  initialSettings: TaskSettings;
  taskTypes: Array<{ key: string; label: string }>;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  // Only the settings the user edited: the rest follow the stored task, so a conflict retry adopts remote changes.
  const [edited, setEdited] = useState<Partial<TaskSettings>>({});
  const settings: TaskSettings = { ...initialSettings, ...edited };

  const form = useEntityForm<Task>({
    entityId: taskId,
    initialTitle,
    initialDescription,
    initialRevision,
    createFn: (data, opts) =>
      createTask(projectId, data as { epic_id: string; title: string; type_key: string }, opts),
    onCreateSuccess: (data) => {
      void navigate(`/projects/${projectId}/tasks/${data.id}`, { replace: true });
    },
    updateFn: (data, opts) => updateTask(projectId, taskId!, data as { title?: string }, opts),
    refetchFn: () => getTask(projectId, taskId!),
    onUpdateSuccess: () => {
      void navigate(`/projects/${projectId}/tasks/${taskId}`, { replace: true });
    },
    getTitle: (tk) => tk.title,
    getDescription: (tk) => tk.description,
    getRevision: (tk) => tk.revision,
    listQueryKey: getListTasksQueryKey(projectId),
    detailQueryKey: getGetTaskQueryKey(projectId, taskId!),
    graphQueryKey: getGetEpicGraphQueryKey(projectId, epicId),
    createBackPath: `/projects/${projectId}/epics/${epicId}`,
    editBackPath: `/projects/${projectId}/tasks/${taskId}`,
    conflictInspectKey: "task.form.conflictPreviousSubmission",
    conflictInspectPath: `/projects/${projectId}/epics/${epicId}`,
  });

  const editSetting = <K extends keyof TaskSettings>(key: K, value: TaskSettings[K]) => {
    setEdited((prev) => ({ ...prev, [key]: value }));
    form.setDirty();
  };

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (isEdit) {
      // Policy fields trigger a capability check server-side, so only real changes ship.
      const changed = Object.entries(edited).filter(
        ([key, value]) => value !== initialSettings[key as keyof TaskSettings],
      );
      form.submitUpdate({
        title: form.title.trim(),
        description: form.description.trim(),
        ...Object.fromEntries(changed),
      });
    } else {
      form.submitCreate({
        epic_id: epicId,
        title: form.title.trim(),
        description: form.description.trim() || undefined,
        ...settings,
      });
    }
  };

  if (form.conflict) {
    return (
      <>
        <Breadcrumbs items={breadcrumbItems} />
        <PageHeader title={t("task.conflict.title")} description={t("task.conflict.description")} />
        <ConflictView
          fields={[
            {
              label: t("task.form.titleLabel"),
              local: form.conflict.localTitle,
              remote: form.conflict.remoteTitle,
            },
            {
              label: t("task.form.descriptionLabel"),
              local: form.conflict.localDescription,
              remote: form.conflict.remoteDescription,
            },
          ]}
          onRetry={form.handleConflictRetry}
          onDiscard={form.handleConflictDiscard}
        />
      </>
    );
  }

  return (
    <>
      <Breadcrumbs items={breadcrumbItems} />
      <PageHeader title={isEdit ? t("task.form.editTitle") : t("task.form.newTitle")} />

      <form className={styles.form} onSubmit={handleSubmit} noValidate>
        <FormField label={t("task.form.titleLabel")} error={form.errors.title}>
          {(props) => (
            <input
              {...props}
              type="text"
              className={inputStyles.input}
              value={form.title}
              onChange={(e) => {
                form.setTitle(e.target.value);
                form.setDirty();
              }}
              required
            />
          )}
        </FormField>

        <FormField label={t("task.form.descriptionLabel")} error={form.errors.description}>
          {(props) => (
            <textarea
              {...props}
              className={inputStyles.textarea}
              value={form.description}
              onChange={(e) => {
                form.setDescription(e.target.value);
                form.setDirty();
              }}
              rows={4}
            />
          )}
        </FormField>

        <TaskSettingsFields
          value={settings}
          onChange={editSetting}
          taskTypes={taskTypes}
          errors={form.errors}
        />

        {form.errors._form ? <p className={styles.formError}>{form.errors._form}</p> : null}
        {form.createConflict && form.conflictInspectPath ? (
          <p className={styles.formLink}>
            <LinkButton to={form.conflictInspectPath}>{t("task.form.inspectTasks")}</LinkButton>
          </p>
        ) : null}
        <div className={styles.actions}>
          <Button type="button" onClick={form.handleCancel}>
            {t("common.action.cancel")}
          </Button>
          <Button
            type="submit"
            variant="primary"
            busy={form.isPending}
            disabled={!form.title.trim() || !settings.type_key}
          >
            {isEdit ? t("task.form.updateSubmit") : t("task.form.createSubmit")}
          </Button>
        </div>
      </form>

      <ConfirmDialog
        open={form.confirmDiscard}
        title={t("task.form.discardTitle")}
        confirmLabel={t("task.form.discardConfirm")}
        onConfirm={form.navigateBack}
        onCancel={() => form.setConfirmDiscard(false)}
      >
        <p>{t("task.form.discardDescription")}</p>
      </ConfirmDialog>
    </>
  );
}
