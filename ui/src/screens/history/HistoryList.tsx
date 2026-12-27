import { useId } from "react";
import { useTranslation } from "react-i18next";
import { useListHistoryInfinite } from "../../api/generated/history/history";
import type { Event } from "../../api/generated/model/event";
import { Button } from "../../components/Button";
import { LoadMore } from "../../components/LoadMore";
import { ErrorState, LoadingState } from "../../components/states";
import { formatDay } from "../../lib/format";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { useRecentDayKeys } from "../../lib/useRecentDayKeys";
import { groupByDay, type DayGroup } from "./groupByDay";
import { HistoryItem } from "./HistoryItem";
import { useEventSubjects } from "./useEventSubjects";
import styles from "./HistoryList.module.css";

interface HistoryListProps {
  projectId: string;
  resourceId?: string;
  /** Name what each event changed, from the project lists; timelines leave this off. */
  subjects?: boolean;
  headingLevel: 3 | 4;
  filter?: (event: Event) => boolean;
  onClearFilters?: () => void;
}

function DaySection({
  projectId,
  headingLevel,
  group,
  days,
  subjectOf,
}: {
  projectId: string;
  headingLevel: 3 | 4;
  group: DayGroup;
  days: { today: string; yesterday: string };
  subjectOf?: (event: Event) => string | undefined;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const title =
    group.key === days.today
      ? t("history.day.today")
      : group.key === days.yesterday
        ? t("history.day.yesterday")
        : formatDay(group.events[0]!.occurred_at);
  const Heading = headingLevel === 3 ? "h3" : "h4";

  return (
    <div className={styles.day}>
      <Heading id={headingId} className={styles.dayTitle}>
        {title}
      </Heading>
      <ol className={styles.list} aria-labelledby={headingId}>
        {group.events.map((event) => (
          <HistoryItem
            key={event.id}
            projectId={projectId}
            event={event}
            subject={subjectOf?.(event)}
          />
        ))}
      </ol>
    </div>
  );
}

/** A project's changes, newest first; narrowed to one resource when `resourceId` is given. */
export function HistoryList({
  projectId,
  resourceId,
  subjects = false,
  headingLevel,
  filter,
  onClearFilters,
}: HistoryListProps) {
  const { t } = useTranslation();
  const history = useListHistoryInfinite(
    projectId,
    resourceId ? { resource_id: resourceId } : undefined,
    { query: cursorPaging },
  );
  const subjectOf = useEventSubjects(projectId, subjects);
  const days = useRecentDayKeys();

  if (history.isPending) return <LoadingState />;
  if (history.isLoadingError) {
    return <ErrorState error={history.error} onRetry={() => void history.refetch()} />;
  }
  const events = loadedItems(history.data);
  if (events.length === 0) return <p className={styles.empty}>{t("history.list.empty")}</p>;

  const matching = filter ? events.filter(filter) : events;

  return (
    <section aria-label={t("history.list.label")}>
      {filter ? (
        <p role="status" className={styles.summary}>
          {t("history.filter.summary", { matching: matching.length, loaded: events.length })}
        </p>
      ) : null}
      {matching.length === 0 ? (
        history.hasNextPage ? (
          <p className={styles.empty}>{t("history.filter.noneLoaded")}</p>
        ) : (
          <div className={styles.empty}>
            <p>{t("history.filter.none")}</p>
            <Button onClick={onClearFilters}>{t("history.filter.clear")}</Button>
          </div>
        )
      ) : (
        groupByDay(matching).map((group) => (
          <DaySection
            key={group.key}
            projectId={projectId}
            headingLevel={headingLevel}
            group={group}
            days={days}
            subjectOf={subjects ? subjectOf : undefined}
          />
        ))
      )}
      <LoadMore
        hasNextPage={history.hasNextPage}
        isFetchingNextPage={history.isFetchingNextPage}
        onLoadMore={() => void history.fetchNextPage()}
        error={history.isFetchNextPageError ? history.error : undefined}
      />
    </section>
  );
}
