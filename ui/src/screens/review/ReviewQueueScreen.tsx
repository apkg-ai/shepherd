import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { FilterBar } from "../../components/FilterBar";
import { PageHeader } from "../../components/PageHeader";
import { Segmented } from "../../components/Segmented";
import { Tabs } from "../../components/Tabs";
import { ErrorState, LoadingState } from "../../components/states";
import { useSearchParam } from "../../lib/useSearchParam";
import { ReviewTable } from "./ReviewTable";
import { useReviewQueue, type PolicyFilter, type QueueTab } from "./useReviewQueue";
import styles from "./ReviewQueueScreen.module.css";

const TABS: readonly QueueTab[] = ["proposals", "plans", "work"];
const POLICIES: readonly PolicyFilter[] = ["human", "agent", "all"];

export function ReviewQueueScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  const [policy, setPolicy] = useSearchParam<PolicyFilter>("policy", POLICIES, "human");
  const [tab, setTab] = useSearchParam<QueueTab>("tab", TABS, "proposals");
  const queue = useReviewQueue(projectId!, policy);

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  const ready = queue.status === "ready";
  const empty =
    tab === "proposals"
      ? policy === "agent"
        ? t("review.queue.proposalsForYou")
        : t("review.queue.noProposals")
      : t("review.queue.empty");

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: t("review.queue.title") },
        ]}
      />
      <PageHeader title={t("review.queue.title")} description={t("review.queue.description")} />
      <FilterBar>
        <Segmented
          label={t("review.queue.waitingFor")}
          showLabel
          options={POLICIES.map((value) => ({
            value,
            label: t(`review.filter.${value}`),
            count: ready ? queue.counts[value] : undefined,
          }))}
          value={policy}
          onChange={setPolicy}
        />
      </FilterBar>
      <Tabs
        label={t("review.queue.tabs")}
        items={TABS.map((key) => ({
          key,
          label: ready ? (
            <>
              {t(`review.tab.${key}`)}{" "}
              <span className={styles.tabCount}>{queue.tabs[key].length}</span>
            </>
          ) : (
            t(`review.tab.${key}`)
          ),
        }))}
        selected={tab}
        onSelect={setTab}
      >
        {queue.status === "pending" ? (
          <LoadingState />
        ) : queue.status === "error" ? (
          <ErrorState error={queue.error} onRetry={queue.retry} />
        ) : (
          <ReviewTable
            key={`${tab}-${policy}`}
            projectId={projectId!}
            rows={queue.tabs[tab]}
            empty={empty}
            capped={tab !== "proposals" && queue.capped}
          />
        )}
      </Tabs>
    </>
  );
}
