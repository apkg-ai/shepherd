import { useState } from "react";
import { Bot } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useListAgentsInfinite } from "../../api/generated/identity/identity";
import type { Actor } from "../../api/generated/model/actor";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { Button } from "../../components/Button";
import { LoadMore } from "../../components/LoadMore";
import { PageHeader } from "../../components/PageHeader";
import badgeStyles from "../../components/StatusBadge.module.css";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { cursorPaging, loadedItems } from "../../lib/paging";
import { CreateAgentDialog } from "./CreateAgentDialog";
import { RevokeAgentDialog } from "./RevokeAgentDialog";
import styles from "./AgentsScreen.module.css";

export function AgentsScreen() {
  const { t } = useTranslation();
  const agents = useListAgentsInfinite(undefined, { query: cursorPaging });
  const [creating, setCreating] = useState(false);
  const [revoking, setRevoking] = useState<Actor | null>(null);

  if (agents.isPending) return <LoadingState />;
  if (agents.isLoadingError) {
    return <ErrorState error={agents.error} onRetry={() => void agents.refetch()} />;
  }

  const items = loadedItems(agents.data);
  const createButton = (
    <Button variant="primary" onClick={() => setCreating(true)}>
      {t("agent.list.create")}
    </Button>
  );

  return (
    <>
      <Breadcrumbs
        items={[{ label: t("common.nav.projects"), to: "/" }, { label: t("agent.list.title") }]}
      />
      <PageHeader
        title={t("agent.list.title")}
        description={t("agent.list.description")}
        actions={items.length > 0 ? createButton : undefined}
      />
      {items.length === 0 ? (
        <EmptyState title={t("agent.list.emptyTitle")} icon={<Bot />}>
          <p className={styles.empty}>{t("agent.list.emptyText")}</p>
          {createButton}
        </EmptyState>
      ) : (
        <ul className={styles.agents} aria-label={t("agent.list.title")}>
          {items.map((agent) => (
            <li key={agent.id} className={styles.agent}>
              <span className={styles.label}>{agent.label}</span>
              <span
                className={badgeStyles.badge}
                data-status={agent.revoked ? "cancelled" : "active"}
              >
                {t(agent.revoked ? "agent.list.revoked" : "agent.list.active")}
              </span>
              {agent.revoked ? null : (
                <span className={styles.actions}>
                  <Button
                    variant="danger"
                    aria-label={t("agent.revoke.open", { label: agent.label })}
                    onClick={() => setRevoking(agent)}
                  >
                    {t("agent.revoke.confirm")}
                  </Button>
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
      <LoadMore
        hasNextPage={agents.hasNextPage}
        isFetchingNextPage={agents.isFetchingNextPage}
        onLoadMore={() => void agents.fetchNextPage()}
      />
      <CreateAgentDialog open={creating} onClose={() => setCreating(false)} />
      {revoking ? (
        <RevokeAgentDialog key={revoking.id} agent={revoking} onClose={() => setRevoking(null)} />
      ) : null}
    </>
  );
}
