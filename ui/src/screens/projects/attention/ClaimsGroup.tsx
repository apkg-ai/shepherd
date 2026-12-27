import { useId, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useActorLabels } from "../../../lib/actors";
import { formatDateTime } from "../../../lib/format";
import { useActiveClaims, useAllTasks } from "../../../lib/projectLists";
import { AttentionGroup } from "./AttentionGroup";
import styles from "../NeedsAttention.module.css";

interface ClaimRow {
  id: string;
  title: string;
  to?: string;
  meta: string;
  expiresAt: string;
}

export function ClaimsGroup({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const titleId = useId();
  const claims = useActiveClaims(projectId);
  const tasks = useAllTasks(projectId);
  const actorLabel = useActorLabels();

  const sources = [claims, tasks];
  const failed = sources.filter((source) => source.isError);
  const status =
    failed.length > 0 ? "error" : sources.some((source) => source.isPending) ? "pending" : "ready";
  const retry = () => {
    for (const source of failed) void source.refetch();
  };

  const rows = useMemo<ClaimRow[]>(() => {
    if (status !== "ready") return [];
    const taskById = new Map((tasks.data ?? []).map((task) => [task.id, task]));
    return [...(claims.data ?? [])]
      .sort((a, b) => Date.parse(a.expires_at) - Date.parse(b.expires_at))
      .map((claim) => {
        const task = taskById.get(claim.task_id);
        return {
          id: claim.id,
          title:
            task?.title ?? t("project.attention.unknownTask", { id: claim.task_id.slice(0, 8) }),
          ...(task ? { to: `/projects/${projectId}/tasks/${task.id}` } : {}),
          meta: t("project.attention.claimMeta", {
            actor: actorLabel(claim.actor_id),
            phase: t(`eligibility.phase.${claim.phase}`),
            time: formatDateTime(claim.expires_at),
          }),
          expiresAt: claim.expires_at,
        };
      });
  }, [claims.data, tasks.data, status, projectId, t, actorLabel]);

  return (
    <AttentionGroup
      titleId={titleId}
      title={t("project.attention.claimsTitle", { count: rows.length })}
      status={status}
      error={failed[0]?.error}
      retry={retry}
      empty={t("project.attention.claimsEmpty")}
      rows={rows}
    >
      {(visible) => (
        <ul className={styles.rows}>
          {visible.map((row) => (
            <li key={row.id} className={styles.row}>
              {row.to ? <Link to={row.to}>{row.title}</Link> : row.title}
              <span className={styles.meta}>{row.meta}</span>
            </li>
          ))}
        </ul>
      )}
    </AttentionGroup>
  );
}
