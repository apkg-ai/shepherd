import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CardGrid } from "./CardGrid";
import { FilterBar } from "./FilterBar";
import { LoadMore } from "./LoadMore";
import { StatusFilter, type FilterValue } from "./StatusFilter";
import styles from "./FilteredCards.module.css";

export interface Paging {
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => unknown;
}

interface FilteredCardsProps<T> {
  items: T[];
  isDone: (item: T) => boolean;
  filter: FilterValue;
  onFilterChange: (filter: FilterValue) => void;
  renderCard: (item: T) => ReactNode;
  /** Set when `items` are the loaded pages of a longer list. */
  paging?: Paging;
}

export function FilteredCards<T>({
  items,
  isDone,
  filter,
  onFilterChange,
  renderCard,
  paging,
}: FilteredCardsProps<T>) {
  const { t } = useTranslation();
  const done = items.filter(isDone);
  const active = items.filter((item) => !isDone(item));
  const visible = filter === "active" ? active : filter === "done" ? done : items;
  const more = paging?.hasNextPage ?? false;

  return (
    <>
      <FilterBar>
        <StatusFilter
          value={filter}
          onChange={onFilterChange}
          counts={{ active: active.length, done: done.length, total: items.length }}
          partial={more}
        />
      </FilterBar>
      {visible.length === 0 ? (
        <p className={styles.noResults}>
          {more ? t("filter.status.noLoadedResults") : t("filter.status.noResults")}
        </p>
      ) : (
        <CardGrid>{visible.map(renderCard)}</CardGrid>
      )}
      {paging ? (
        <LoadMore
          hasNextPage={paging.hasNextPage}
          isFetchingNextPage={paging.isFetchingNextPage}
          onLoadMore={() => void paging.fetchNextPage()}
        />
      ) : null}
    </>
  );
}
