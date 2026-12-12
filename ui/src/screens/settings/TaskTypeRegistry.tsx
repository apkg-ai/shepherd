import { useId } from "react";
import { useTranslation } from "react-i18next";
import { useListTaskTypesInfinite } from "../../api/generated/task-types/task-types";
import { LoadMore } from "../../components/LoadMore";
import { ErrorState, LoadingState } from "../../components/states";
import { cursorPaging, loadedItems, MAX_PAGE } from "../../lib/paging";
import { CreateTaskTypeForm } from "./CreateTaskTypeForm";
import { TaskTypeRow } from "./TaskTypeRow";
import styles from "./ProjectSettingsScreen.module.css";

export function TaskTypeRegistry({
  projectId,
  readOnly,
}: {
  projectId: string;
  readOnly: boolean;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const types = useListTaskTypesInfinite(
    projectId,
    { include_archived: true, limit: MAX_PAGE },
    { query: cursorPaging },
  );

  return (
    <section aria-labelledby={headingId} className={styles.section}>
      <h2 id={headingId} className={styles.heading}>
        {t("settings.types.title")}
      </h2>
      <p className={styles.intro}>{t("settings.types.description")}</p>
      {types.isPending ? (
        <LoadingState />
      ) : types.isLoadingError ? (
        <ErrorState error={types.error} onRetry={() => void types.refetch()} />
      ) : (
        <>
          <ul className={styles.types}>
            {loadedItems(types.data).map((type) => (
              <TaskTypeRow key={type.id} projectId={projectId} type={type} readOnly={readOnly} />
            ))}
          </ul>
          <LoadMore
            hasNextPage={types.hasNextPage}
            isFetchingNextPage={types.isFetchingNextPage}
            onLoadMore={() => void types.fetchNextPage()}
          />
        </>
      )}
      {readOnly ? null : <CreateTaskTypeForm projectId={projectId} />}
    </section>
  );
}
