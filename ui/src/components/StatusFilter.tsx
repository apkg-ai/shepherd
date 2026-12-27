import { useTranslation } from "react-i18next";
import { Segmented, type SegmentedOption } from "./Segmented";

export type FilterValue = "active" | "done" | "all";

export const STATUS_FILTERS: readonly FilterValue[] = ["active", "done", "all"];

interface StatusFilterProps {
  value: FilterValue;
  onChange: (value: FilterValue) => void;
  counts: { active: number; done: number; total: number };
  /** Counts cover loaded pages only, so each is a lower bound. */
  partial?: boolean;
  label?: string;
  showLabel?: boolean;
}

export function StatusFilter({
  value,
  onChange,
  counts,
  partial = false,
  label,
  showLabel = false,
}: StatusFilterProps) {
  const { t } = useTranslation();

  const count = (n: number) => (partial ? t("filter.status.atLeast", { count: n }) : n);
  const options: SegmentedOption<FilterValue>[] = [
    { value: "active", label: t("filter.status.active"), count: count(counts.active) },
    { value: "done", label: t("filter.status.done"), count: count(counts.done) },
    { value: "all", label: t("filter.status.all"), count: count(counts.total) },
  ];

  return (
    <Segmented
      label={label ?? t("filter.status.label")}
      showLabel={showLabel}
      options={options}
      value={value}
      onChange={onChange}
    />
  );
}
