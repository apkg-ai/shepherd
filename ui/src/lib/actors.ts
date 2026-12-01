import { useTranslation } from "react-i18next";
import { useGetBrowserSession } from "../api/generated/identity/identity";
import { useAllAgents } from "./paging";

/**
 * Display names for actor IDs on historical records: the signed-in owner and
 * registered agents (revoked ones included); anything else, such as the
 * system actor, shows a short ID.
 */
export function useActorLabels(): (actorId: string) => string {
  const { t } = useTranslation();
  const session = useGetBrowserSession();
  const agents = useAllAgents();
  const owner = session.data?.actor;
  return (actorId) => {
    if (owner && actorId === owner.id) return t("common.actor.owner", { label: owner.label });
    const agent = agents.data?.find((candidate) => candidate.id === actorId);
    if (agent) return t("common.actor.agent", { label: agent.label });
    return t("common.actor.unknown", { id: actorId.slice(0, 8) });
  };
}
