import { useParams, useSearchParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { PageHeader } from "../../components/PageHeader";
import { Tabs } from "../../components/Tabs";
import { ErrorState, LoadingState } from "../../components/states";
import { PendingSubmissions, type PolicyFilter } from "./PendingSubmissions";
import { Proposals } from "./Proposals";
import styles from "./ReviewQueueScreen.module.css";

const TABS = ["proposals", "plans", "work"] as const;
type Tab = (typeof TABS)[number];
const POLICIES: readonly PolicyFilter[] = ["human", "agent", "all"];

const isTab = (value: string | null): value is Tab => TABS.includes(value as Tab);
const isPolicy = (value: string | null): value is PolicyFilter =>
  POLICIES.includes(value as PolicyFilter);

export function ReviewQueueScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const [searchParams, setSearchParams] = useSearchParams();
  const project = useGetProject(projectId!);
  const tabParam = searchParams.get("tab");
  const policyParam = searchParams.get("policy");
  const tab: Tab = isTab(tabParam) ? tabParam : "proposals";
  const policy: PolicyFilter = isPolicy(policyParam) ? policyParam : "human";

  const update = (next: { tab?: Tab; policy?: PolicyFilter }) => {
    const params = new URLSearchParams(searchParams);
    if (next.tab) params.set("tab", next.tab);
    if (next.policy) params.set("policy", next.policy);
    setSearchParams(params, { replace: true });
  };

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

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
      <div className={styles.body}>
        <Tabs
          label={t("review.queue.tabs")}
          items={TABS.map((key) => ({ key, label: t(`review.tab.${key}`) }))}
          selected={tab}
          onSelect={(key) => update({ tab: key })}
        >
          {tab === "proposals" ? (
            <Proposals projectId={projectId!} />
          ) : (
            <>
              <div className={styles.filter}>
                <FormField label={t("review.queue.policyFilter")}>
                  {(props) => (
                    <select
                      {...props}
                      className={inputStyles.select}
                      value={policy}
                      onChange={(event) => update({ policy: event.target.value as PolicyFilter })}
                    >
                      {POLICIES.map((value) => (
                        <option key={value} value={value}>
                          {t(`review.filter.${value}`)}
                        </option>
                      ))}
                    </select>
                  )}
                </FormField>
              </div>
              <PendingSubmissions
                projectId={projectId!}
                kind={tab === "plans" ? "plan" : "work"}
                policy={policy}
              />
            </>
          )}
        </Tabs>
      </div>
    </>
  );
}
