import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronUp } from "lucide-react";
import type { ReactNode } from "react";
import { ProgressCounts } from "../../components/ProgressCounts";
import { StatusBadge } from "../../components/StatusBadge";
import type { Counts } from "../../api/generated/model/counts";
import styles from "./NodeContent.module.css";

export interface NodeContentProps {
  typeIcon?: ReactNode;
  title: string;
  status: string;
  counts: Counts;
  unit: "epic" | "task";
  expandable: boolean;
  expanded: boolean;
  selected: boolean;
  dimmed: boolean;
  onExpandClick?: (e: React.MouseEvent) => void;
  expandAriaLabel?: string;
}

export function NodeContent({
  typeIcon,
  title,
  status,
  counts,
  unit,
  expandable,
  expanded,
  selected,
  dimmed,
  onExpandClick,
  expandAriaLabel,
}: NodeContentProps) {
  const { t } = useTranslation();

  return (
    <div
      className={styles.node}
      data-status={status}
      data-selected={selected || false}
      data-dimmed={dimmed || false}
      data-expanded={expanded || false}
    >
      <div className={styles.content}>
        <div className={styles.title}>
          {typeIcon && <span className={styles.typeIcon}>{typeIcon}</span>}
          {title}
        </div>
        <div className={styles.tags}>
          <StatusBadge status={status} />
          {counts.total > 0 && <ProgressCounts counts={counts} unit={unit} />}
        </div>
      </div>
      {expandable && onExpandClick && (
        <button
          type="button"
          className={styles.expandToggle}
          onClick={onExpandClick}
          onDoubleClick={(e) => e.stopPropagation()}
          aria-label={
            expandAriaLabel ??
            (expanded ? t("graph.action.collapseTasks") : t("graph.action.expandTasks"))
          }
        >
          {expanded ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
        </button>
      )}
    </div>
  );
}
