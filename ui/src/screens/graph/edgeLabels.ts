import type { Edge } from "@xyflow/react";
import type { TFunction } from "i18next";

/** Screen-reader labels naming the nodes each edge joins; edges only join nodes of their own graph. */
export function labelEdges<E extends Edge>(
  edges: E[],
  titles: ReadonlyMap<string, string>,
  t: TFunction,
): E[] {
  const title = (id: string) => titles.get(id) ?? id;
  return edges.map((e) => ({
    ...e,
    ariaLabel: e.id.startsWith("__start_")
      ? t("graph.edge.startTo", { title: title(e.target) })
      : e.id.startsWith("__end_")
        ? t("graph.edge.toEnd", { title: title(e.source) })
        : t("graph.edge.link", { source: title(e.source), target: title(e.target) }),
  }));
}
