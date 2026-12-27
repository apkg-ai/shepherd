import { useTranslation } from "react-i18next";
import { useParams, useSearchParams } from "react-router";
import { useGetBrowserSession } from "../../api/generated/identity/identity";
import { useGetProject } from "../../api/generated/projects/projects";
import type { Event } from "../../api/generated/model/event";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { PageHeader } from "../../components/PageHeader";
import { ErrorState, LoadingState } from "../../components/states";
import { useAllAgents } from "../../lib/paging";
import { useSearchParam } from "../../lib/useSearchParam";
import {
  HISTORY_BYS,
  HISTORY_KINDS,
  KIND_TYPES,
  type HistoryBy,
  type HistoryKind,
} from "./historyFilters";
import { HistoryFilters } from "./HistoryFilters";
import { HistoryList } from "./HistoryList";

export function HistoryScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  const [kind, setKind] = useSearchParam<HistoryKind>("kind", HISTORY_KINDS, "all");
  const [by, setBy] = useSearchParam<HistoryBy>("by", HISTORY_BYS, "anyone");
  const session = useGetBrowserSession();
  const agents = useAllAgents();
  const [, setSearchParams] = useSearchParams();

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  const clearFilters = () => {
    setSearchParams(
      (prev) => {
        const params = new URLSearchParams(prev);
        params.delete("kind");
        params.delete("by");
        return params;
      },
      { replace: true },
    );
  };

  const types = KIND_TYPES[kind];
  const ownerId = session.data?.actor.id;
  const agentIds = new Set(agents.data?.map((agent) => agent.id) ?? []);
  const filter: ((event: Event) => boolean) | undefined =
    kind === "all" && by === "anyone"
      ? undefined
      : (event) => {
          if (types !== undefined && !types.includes(event.type)) return false;
          switch (by) {
            case "you":
              return event.actor_id === ownerId;
            case "agents":
              return agentIds.has(event.actor_id);
            case "system":
              return event.action.startsWith("system.");
            default:
              return true;
          }
        };

  // No "no match" message may flash while the actor list the filter reads is in flight.
  const actorListPending =
    (by === "you" && session.isPending) || (by === "agents" && agents.isPending);
  const actorListFailed = by === "agents" && agents.isLoadingError;

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: t("history.page.title") },
        ]}
      />
      <PageHeader title={t("history.page.title")} description={t("history.page.description")} />
      <HistoryFilters kind={kind} by={by} onKindChange={setKind} onByChange={setBy} />
      {actorListPending ? (
        <LoadingState />
      ) : actorListFailed ? (
        <ErrorState error={agents.error} onRetry={() => void agents.refetch()} />
      ) : (
        <HistoryList
          projectId={projectId!}
          subjects
          headingLevel={3}
          filter={filter}
          onClearFilters={clearFilters}
        />
      )}
    </>
  );
}
