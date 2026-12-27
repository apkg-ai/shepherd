import { useId } from "react";
import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../../api/generated/projects/projects";
import { useGetEpic } from "../../../api/generated/epics/epics";
import { useGetGoal } from "../../../api/generated/goals/goals";
import { useGetTask } from "../../../api/generated/tasks/tasks";
import { useListClaims } from "../../../api/generated/claims/claims";
import { Breadcrumbs } from "../../../components/Breadcrumbs";
import { DetailLayout } from "../../../components/DetailLayout";
import { EligibilityPanel } from "../../../components/EligibilityPanel";
import { LinkButton } from "../../../components/LinkButton";
import { PageHeader } from "../../../components/PageHeader";
import { PhaseBadge } from "../../../components/PhaseBadge";
import { StatusBadge } from "../../../components/StatusBadge";
import { ErrorState, LoadingState } from "../../../components/states";
import sidePanel from "../../../components/SidePanel.module.css";
import { useLease } from "../../../lib/leases";
import { useAllTaskTypes } from "../../../lib/paging";
import { DocumentsSection } from "../../documents/DocumentsSection";
import { Timeline } from "../../history/Timeline";
import { SubmissionHistory } from "../../review/SubmissionHistory";
import { TaskPlanSection } from "./TaskPlanSection";
import { TaskActions } from "./TaskActions";
import { TaskFacts } from "./TaskFacts";
import { TaskSessions } from "./TaskSessions";
import styles from "./TaskDetailScreen.module.css";

export function TaskDetailScreen() {
  const { t } = useTranslation();
  const { projectId, taskId } = useParams<{ projectId: string; taskId: string }>();
  const nextStepId = useId();
  const project = useGetProject(projectId!);
  const task = useGetTask(projectId!, taskId!);
  const claims = useListClaims(projectId!, { task_id: taskId!, active: true });
  const { lease } = useLease(taskId!);

  const epic = useGetEpic(projectId!, task.data?.epic_id ?? "", {
    query: { enabled: Boolean(task.data?.epic_id) },
  });
  const goal = useGetGoal(projectId!, epic.data?.goal_id ?? "", {
    query: { enabled: Boolean(epic.data?.goal_id) },
  });
  const taskTypes = useAllTaskTypes(projectId!);

  if (project.isPending || task.isPending) return <LoadingState />;
  if (task.isLoadingError) {
    return <ErrorState error={task.error} onRetry={() => void task.refetch()} />;
  }
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  const taskData = task.data;
  const typeLabel =
    taskTypes.data?.find((tt) => tt.key === taskData.type_key)?.label ?? taskData.type_key;
  // No claim while the list loads or fails: the server's reasons still explain.
  const claim = claims.data?.items[0];
  // A stored lease outlives its claim, so only the server's active claim confirms it.
  const holdsLease = lease !== undefined && claim?.id === lease.claimId;

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          ...(goal.data
            ? [{ label: goal.data.title, to: `/projects/${projectId}/goals/${goal.data.id}` }]
            : []),
          ...(epic.data
            ? [{ label: epic.data.title, to: `/projects/${projectId}/epics/${epic.data.id}` }]
            : []),
          { label: taskData.title },
        ]}
      />

      <PageHeader
        title={taskData.title}
        description={taskData.description || undefined}
        actions={
          <LinkButton to={`/projects/${projectId}/tasks/${taskId}/edit`}>
            {t("task.detail.edit")}
          </LinkButton>
        }
      >
        <div className={styles.badges}>
          <StatusBadge status={taskData.status} />
          {taskData.status !== "cancelled" && taskData.status !== "done" && (
            <PhaseBadge phase={taskData.phase} />
          )}
        </div>
      </PageHeader>

      <DetailLayout
        aside={
          <div className={sidePanel.panel}>
            <section className={sidePanel.section} aria-labelledby={nextStepId}>
              <h3 id={nextStepId} className={sidePanel.heading}>
                {t("task.detail.nextStep")}
              </h3>
              {holdsLease ? null : (
                <EligibilityPanel
                  bare
                  kind="task"
                  claim={claim}
                  eligibility={taskData.eligibility}
                  projectId={projectId!}
                  subjectId={taskData.id}
                />
              )}
              <TaskActions
                projectId={projectId!}
                taskId={taskId!}
                revision={taskData.revision}
                eligibility={taskData.eligibility}
              />
            </section>
            <TaskFacts task={taskData} typeLabel={typeLabel} />
          </div>
        }
      >
        {taskData.blocks.length > 0 ? (
          <section className={styles.lifecycle} aria-label={t("task.detail.blocked")}>
            <h3 className={styles.lifecycleTitle}>{t("task.detail.blocked")}</h3>
            {taskData.blocks.map((block, i) => (
              <p key={i} className={styles.lifecycleReason}>
                {t("task.detail.blockReason", { reason: block.reason })}
              </p>
            ))}
          </section>
        ) : null}

        {taskData.waivers.length > 0 ? (
          <section className={styles.lifecycle} aria-label={t("task.detail.waived")}>
            <h3 className={styles.lifecycleTitle}>{t("task.detail.waived")}</h3>
            {taskData.waivers.map((waiver, i) => (
              <p key={i} className={styles.lifecycleReason}>
                {t("task.detail.waiveReason", { reason: waiver.reason })}
              </p>
            ))}
          </section>
        ) : null}

        {taskData.cancellations.length > 0 ? (
          <section className={styles.lifecycle} aria-label={t("task.detail.cancelled")}>
            <h3 className={styles.lifecycleTitle}>{t("task.detail.cancelled")}</h3>
            {taskData.cancellations.map((cancellation, i) => (
              <p key={i} className={styles.lifecycleReason}>
                {t("task.detail.cancelReason", { reason: cancellation.reason })}
              </p>
            ))}
          </section>
        ) : null}

        {taskData.planning_required ? (
          <TaskPlanSection projectId={projectId!} task={taskData} />
        ) : null}

        <DocumentsSection
          projectId={projectId!}
          ownerKind="task"
          ownerId={taskId!}
          heading={t("document.section.title")}
        />

        <SubmissionHistory projectId={projectId!} taskId={taskId!} />

        <TaskSessions projectId={projectId!} taskId={taskId!} />

        <Timeline projectId={projectId!} resourceId={taskId!} />
      </DetailLayout>
    </>
  );
}
