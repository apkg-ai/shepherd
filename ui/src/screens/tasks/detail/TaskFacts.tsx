import { useTranslation } from "react-i18next";
import type { Task } from "../../../api/generated/model/task";
import { formatDateTime } from "../../../lib/format";
import sidePanel from "../../../components/SidePanel.module.css";

function reviewLabel(t: (key: string) => string, policy: string): string {
  const key = `common.review.${policy}`;
  const translated = t(key);
  return translated === key ? policy : translated;
}

export function TaskFacts({ task, typeLabel }: { task: Task; typeLabel: string }) {
  const { t } = useTranslation();
  return (
    <section className={sidePanel.section} aria-label={t("task.detail.metadata")}>
      <h3 className={sidePanel.heading}>{t("task.detail.details")}</h3>
      <dl className={sidePanel.facts}>
        <dt>{t("task.detail.type")}</dt>
        <dd>{typeLabel}</dd>
        <dt>{t("task.detail.planningRequired")}</dt>
        <dd>
          {task.planning_required
            ? t("task.detail.planningRequiredYes")
            : t("task.detail.planningRequiredNo")}
        </dd>
        <dt>{t("task.detail.planReview")}</dt>
        <dd>{reviewLabel(t, task.plan_review)}</dd>
        <dt>{t("task.detail.workReview")}</dt>
        <dd>{reviewLabel(t, task.work_review)}</dd>
        <dt>{t("task.detail.createdAt")}</dt>
        <dd>{formatDateTime(task.created_at)}</dd>
        <dt>{t("task.detail.updatedAt")}</dt>
        <dd>{formatDateTime(task.updated_at)}</dd>
      </dl>
    </section>
  );
}
