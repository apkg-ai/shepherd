import { useId } from "react";
import styles from "./Segmented.module.css";

export interface SegmentedOption<V extends string> {
  value: V;
  label: string;
  count?: number | string;
}

interface SegmentedProps<V extends string> {
  label: string;
  showLabel?: boolean;
  options: readonly SegmentedOption<V>[];
  value: V;
  onChange: (value: V) => void;
}

export function Segmented<V extends string>({
  label,
  showLabel = false,
  options,
  value,
  onChange,
}: SegmentedProps<V>) {
  const id = useId();
  const labelId = `${id}-label`;

  return (
    <div className={styles.root}>
      {showLabel ? (
        <span id={labelId} className={styles.label}>
          {label}
        </span>
      ) : null}
      <div
        className={styles.group}
        role="group"
        aria-label={showLabel ? undefined : label}
        aria-labelledby={showLabel ? labelId : undefined}
      >
        {options.map((option) => (
          <button
            key={option.value}
            type="button"
            className={value === option.value ? styles.active : styles.option}
            aria-pressed={value === option.value}
            onClick={() => onChange(option.value)}
          >
            {option.label}
            {option.count !== undefined ? (
              <>
                {" "}
                <span className={styles.count}>{option.count}</span>
              </>
            ) : null}
          </button>
        ))}
      </div>
    </div>
  );
}
