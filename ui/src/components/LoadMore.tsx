import { useTranslation } from "react-i18next";
import { Button } from "./Button";
import { ErrorState } from "./states";
import styles from "./LoadMore.module.css";

/**
 * Cursor-pagination footer for infinite queries: a button while more pages
 * exist, nothing once the cursor is exhausted. A failed next page shows its
 * error with a retry, leaving the loaded items in place.
 */
export function LoadMore({
  hasNextPage,
  isFetchingNextPage,
  onLoadMore,
  error,
}: {
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  onLoadMore: () => void;
  /** The query error when its last next-page fetch failed. */
  error?: unknown;
}) {
  const { t } = useTranslation();
  if (error && !isFetchingNextPage) return <ErrorState error={error} onRetry={onLoadMore} />;
  if (!hasNextPage) return null;
  return (
    <div className={styles.wrap}>
      <Button busy={isFetchingNextPage} onClick={onLoadMore}>
        {t("common.action.loadMore")}
      </Button>
    </div>
  );
}
