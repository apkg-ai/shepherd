import { useTranslation } from "react-i18next";
import { FilterBar } from "../../components/FilterBar";
import { FilterSelect } from "../../components/FilterSelect";
import { Segmented } from "../../components/Segmented";
import {
  BY_LABEL_KEYS,
  HISTORY_BYS,
  HISTORY_KINDS,
  KIND_LABEL_KEYS,
  type HistoryBy,
  type HistoryKind,
} from "./historyFilters";

interface HistoryFiltersProps {
  kind: HistoryKind;
  by: HistoryBy;
  onKindChange: (kind: HistoryKind) => void;
  onByChange: (by: HistoryBy) => void;
}

/** The history page's two filters; the screen keeps both values in the URL. */
export function HistoryFilters({ kind, by, onKindChange, onByChange }: HistoryFiltersProps) {
  const { t } = useTranslation();
  return (
    <FilterBar>
      <FilterSelect
        label={t("history.filter.show")}
        value={kind}
        options={HISTORY_KINDS.map((value) => ({ value, label: t(KIND_LABEL_KEYS[value]) }))}
        onChange={(value) => onKindChange(value as HistoryKind)}
      />
      <Segmented
        label={t("history.filter.by")}
        showLabel
        options={HISTORY_BYS.map((value) => ({ value, label: t(BY_LABEL_KEYS[value]) }))}
        value={by}
        onChange={onByChange}
      />
    </FilterBar>
  );
}
