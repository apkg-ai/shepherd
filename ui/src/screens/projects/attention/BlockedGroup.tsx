import { useId, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { Layers, ListTodo } from "lucide-react";
import { useAllEpics, useAllTasks } from "../../../lib/projectLists";
import { formatRelative } from "../../../lib/format";
import { isClosed } from "../../../lib/status";
import { AttentionGroup } from "./AttentionGroup";
import styles from "../NeedsAttention.module.css";

interface BlockedRow {
  id: string;
  kind: "task" | "epic";
  title: string;
  to: string;
  reason: string;
  since: string;
}

export function BlockedGroup({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const titleId = useId();
  const tasks = useAllTasks(projectId);
  const epics = useAllEpics(projectId);

  const sources = [tasks, epics];
  const failed = sources.filter((source) => source.isError);
  const status =
    failed.length > 0 ? "error" : sources.some((source) => source.isPending) ? "pending" : "ready";
  const retry = () => {
    for (const source of failed) void source.refetch();
  };

  const rows = useMemo<BlockedRow[]>(() => {
    if (status !== "ready") return [];
    const blocked: BlockedRow[] = [];
    for (const task of tasks.data ?? []) {
      if (task.blocks.length > 0 && !isClosed(task)) {
        blocked.push({
          id: task.id,
          kind: "task",
          title: task.title,
          to: `/projects/${projectId}/tasks/${task.id}`,
          reason: task.blocks[0]!.reason,
          since: task.blocks[0]!.created_at,
        });
      }
    }
    for (const epic of epics.data ?? []) {
      if (epic.blocks.length > 0 && !isClosed(epic)) {
        blocked.push({
          id: epic.id,
          kind: "epic",
          title: epic.title,
          to: `/projects/${projectId}/epics/${epic.id}`,
          reason: epic.blocks[0]!.reason,
          since: epic.blocks[0]!.created_at,
        });
      }
    }
    return blocked.sort((a, b) => Date.parse(b.since) - Date.parse(a.since));
  }, [tasks.data, epics.data, status, projectId]);

  return (
    <AttentionGroup
      titleId={titleId}
      title={t("project.attention.blockedTitle", { count: rows.length })}
      status={status}
      error={failed[0]?.error}
      retry={retry}
      empty={t("project.attention.blockedEmpty")}
      rows={rows}
    >
      {(visible) => (
        <ul className={styles.rows}>
          {visible.map((row) => (
            <li key={row.id} className={styles.row}>
              <span className={styles.kind} aria-hidden="true">
                {row.kind === "task" ? <ListTodo size={14} /> : <Layers size={14} />}
              </span>{" "}
              <Link to={row.to}>{row.title}</Link>
              <span className={styles.reason}>{row.reason}</span>
              <span className={styles.meta}>
                <time dateTime={row.since}>{formatRelative(row.since)}</time>
              </span>
            </li>
          ))}
        </ul>
      )}
    </AttentionGroup>
  );
}
