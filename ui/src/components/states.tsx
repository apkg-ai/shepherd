import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link, useInRouterContext, useParams } from "react-router";
import { isShepherdError } from "../api/problem";
import { Button } from "./Button";
import styles from "./states.module.css";

export function LoadingState({ label }: { label?: string }) {
  const { t } = useTranslation();
  return (
    <p className={styles.state} role="status">
      {label ?? t("common.state.loading")}
    </p>
  );
}

export function EmptyState({
  title,
  icon,
  children,
}: {
  title: string;
  icon?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className={styles.empty}>
      {icon ? (
        <span className={styles.emptyIcon} aria-hidden="true">
          {icon}
        </span>
      ) : null}
      <p className={styles.emptyTitle}>{title}</p>
      {children}
    </div>
  );
}

/** Where a missing resource's reader can go next: its project, or the registry. */
function ParentLink() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId?: string }>();
  return projectId ? (
    <Link to={`/projects/${projectId}`}>{t("common.action.backToProject")}</Link>
  ) : (
    <Link to="/">{t("common.action.backHome")}</Link>
  );
}

export function ErrorState({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  const { t } = useTranslation();
  const inRouter = useInRouterContext();
  const problem = isShepherdError(error) ? error : undefined;
  const status = problem?.status;

  let title = problem?.title ?? t("common.error.title");
  let detail = problem?.detail;
  if (status === 403) {
    title = t("common.error.forbiddenTitle");
    detail = problem?.detail ?? t("common.error.forbiddenDetail");
  } else if (status === 404) {
    title = t("common.error.notFoundTitle");
  } else if (error instanceof TypeError) {
    title = t("common.error.unreachableTitle");
    detail = t("common.error.unreachableDetail");
  }
  // Retrying cannot grant a capability or find a missing record.
  const canRetry = onRetry && status !== 403 && status !== 404;
  const requestId = status !== undefined && status >= 500 ? problem?.requestId : undefined;

  return (
    <div className={styles.state} role="alert">
      <p className={styles.errorTitle}>{title}</p>
      {detail ? <p className={styles.errorDetail}>{detail}</p> : null}
      {requestId ? (
        <p className={styles.errorDetail}>
          {t("common.error.requestId")} <code>{requestId}</code>
        </p>
      ) : null}
      {status === 404 && inRouter ? <ParentLink /> : null}
      {canRetry ? <Button onClick={onRetry}>{t("common.action.retry")}</Button> : null}
    </div>
  );
}
