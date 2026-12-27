import { useTranslation } from "react-i18next";
import { Maximize, Plus, RotateCcw, ZoomIn, ZoomOut } from "lucide-react";
import styles from "./GraphToolbar.module.css";

interface GraphToolbarProps {
  onFit: () => void;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onResetLayout?: () => void;
  onAddDependency: () => void;
  hasSelection: boolean;
}

/** Floating inside the graph canvas; `.floating` is absolute, so never render it outside one. */
export function GraphToolbar({
  onFit,
  onZoomIn,
  onZoomOut,
  onResetLayout,
  onAddDependency,
  hasSelection,
}: GraphToolbarProps) {
  const { t } = useTranslation();

  return (
    <div
      role="group"
      aria-label={t("graph.toolbar.label")}
      className={`${styles.toolbar} ${styles.floating}`}
    >
      <button
        type="button"
        className={styles.iconBtn}
        onClick={onZoomIn}
        aria-label={t("graph.action.zoomIn")}
        title={t("graph.action.zoomIn")}
      >
        <ZoomIn size={16} />
      </button>
      <button
        type="button"
        className={styles.iconBtn}
        onClick={onZoomOut}
        aria-label={t("graph.action.zoomOut")}
        title={t("graph.action.zoomOut")}
      >
        <ZoomOut size={16} />
      </button>
      <button
        type="button"
        className={styles.iconBtn}
        onClick={onFit}
        aria-label={t("graph.action.fit")}
        title={t("graph.action.fit")}
      >
        <Maximize size={16} />
      </button>
      {onResetLayout && (
        <button
          type="button"
          className={styles.iconBtn}
          onClick={onResetLayout}
          aria-label={t("graph.action.resetLayout")}
          title={t("graph.action.resetLayout")}
        >
          <RotateCcw size={16} />
        </button>
      )}
      <div className={styles.separator} />
      <button
        type="button"
        className={styles.iconBtn}
        onClick={onAddDependency}
        disabled={!hasSelection}
        aria-label={t("graph.action.addDependency")}
        title={t("graph.action.addDependency")}
      >
        <Plus size={16} />
      </button>
    </div>
  );
}
