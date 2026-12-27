import { useTranslation } from "react-i18next";
import type { TaskPhase } from "../api/generated/model/taskPhase";
import { PHASE_LABEL_KEYS } from "../lib/phaseLabels";
import styles from "./PhaseBadge.module.css";

interface PhaseBadgeProps {
  phase: string;
}

export function PhaseBadge({ phase }: PhaseBadgeProps) {
  const { t } = useTranslation();
  const key = phase in PHASE_LABEL_KEYS ? PHASE_LABEL_KEYS[phase as TaskPhase] : undefined;
  return (
    <span className={styles.badge} data-phase={phase}>
      {key ? t(key) : phase}
    </span>
  );
}
