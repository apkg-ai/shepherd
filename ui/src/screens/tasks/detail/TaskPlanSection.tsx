import { useId } from "react";
import { Link } from "react-router";
import { useTranslation } from "react-i18next";
import { useListDocumentsInfinite } from "../../../api/generated/documents/documents";
import type { Task } from "../../../api/generated/model/task";
import { LinkButton } from "../../../components/LinkButton";
import { LoadMore } from "../../../components/LoadMore";
import { ErrorState, LoadingState } from "../../../components/states";
import { cursorPaging, loadedItems } from "../../../lib/paging";
import { documentPath, newDocumentPath } from "../../documents/owner";
import { SelectPlanButton } from "../../documents/SelectPlanButton";
import { submissionPath } from "../../review/paths";
import { useSelectedPlan } from "./useSelectedPlan";
import styles from "./TaskPlanSection.module.css";

export function TaskPlanSection({ projectId, task }: { projectId: string; task: Task }) {
  const { t } = useTranslation();
  const headingId = useId();
  const { selectedId, revision, document } = useSelectedPlan(projectId, task);
  const plans = useListDocumentsInfinite(
    projectId,
    { owner_kind: "task", owner_id: task.id, kind: "plan" },
    { query: cursorPaging },
  );
  const acceptedId = task.accepted_plan_submission_ids[0];
  const canSelect = task.eligibility.allowed_actions.includes("selectTaskPlan");

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <div className={styles.header}>
        <h3 id={headingId} className={styles.title}>
          {t("task.plan.title")}
        </h3>
        <LinkButton to={newDocumentPath(projectId, "task", task.id, "plan")}>
          {t("task.plan.write")}
        </LinkButton>
      </div>

      {!selectedId ? (
        <p className={styles.muted}>{t("task.plan.noneSelected")}</p>
      ) : revision.isLoadingError ? (
        <ErrorState error={revision.error} onRetry={() => void revision.refetch()} />
      ) : document.isLoadingError ? (
        <ErrorState error={document.error} onRetry={() => void document.refetch()} />
      ) : !revision.data || !document.data ? (
        <LoadingState />
      ) : (
        <p className={styles.selected}>
          {t("task.plan.selected")}{" "}
          <Link to={documentPath(projectId, document.data.id, revision.data.id)}>
            {t("task.plan.revisionLabel", {
              title: document.data.title,
              number: revision.data.number,
            })}
          </Link>
          {" · "}
          {acceptedId ? (
            <Link to={submissionPath(projectId, acceptedId)}>{t("task.plan.accepted")}</Link>
          ) : (
            t("task.plan.notAccepted")
          )}
        </p>
      )}

      {plans.isPending ? null : !plans.data ? (
        <ErrorState error={plans.error} onRetry={() => void plans.refetch()} />
      ) : (
        <>
          <ul className={styles.list}>
            {loadedItems(plans.data).map((plan) => (
              <li key={plan.id} className={styles.item}>
                <Link to={documentPath(projectId, plan.id)}>
                  {t("task.plan.latestLabel", { title: plan.title, number: plan.revision })}
                </Link>
                {plan.latest_revision_id === selectedId ? (
                  <span className={styles.muted}>{t("task.plan.isSelected")}</span>
                ) : canSelect ? (
                  <SelectPlanButton
                    projectId={projectId}
                    task={task}
                    revisionId={plan.latest_revision_id}
                    label={t("task.plan.use", { number: plan.revision })}
                  />
                ) : null}
              </li>
            ))}
          </ul>
          <LoadMore
            hasNextPage={plans.hasNextPage}
            isFetchingNextPage={plans.isFetchingNextPage}
            onLoadMore={() => void plans.fetchNextPage()}
            error={plans.isFetchNextPageError ? plans.error : undefined}
          />
        </>
      )}
    </section>
  );
}
