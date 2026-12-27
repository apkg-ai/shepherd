import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ErrorState } from "../../../components/states";
import styles from "../NeedsAttention.module.css";

const PAGE = 5;

interface AttentionGroupProps<T> {
  titleId: string;
  title: string;
  status: "pending" | "error" | "ready";
  error?: unknown;
  retry?: () => void;
  empty: string;
  rows: T[];
  footer?: ReactNode;
  children: (visibleRows: T[]) => ReactNode;
}

export function AttentionGroup<T>({
  titleId,
  title,
  status,
  error,
  retry,
  empty,
  rows,
  footer,
  children,
}: AttentionGroupProps<T>) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const visible = expanded ? rows : rows.slice(0, PAGE);

  return (
    <section aria-labelledby={titleId} className={styles.group}>
      <h4 id={titleId} className={styles.groupTitle}>
        {title}
      </h4>
      {status === "pending" ? (
        <p className={styles.note}>{t("common.state.loading")}</p>
      ) : status === "error" ? (
        <ErrorState error={error} onRetry={retry} />
      ) : rows.length === 0 ? (
        <p className={styles.note}>{empty}</p>
      ) : (
        <>
          {children(visible)}
          {!expanded && rows.length > PAGE ? (
            <button type="button" className={styles.showAll} onClick={() => setExpanded(true)}>
              {t("project.attention.showAll", { count: rows.length })}
            </button>
          ) : null}
        </>
      )}
      {footer}
    </section>
  );
}
