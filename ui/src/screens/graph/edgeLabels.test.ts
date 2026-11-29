import { describe, expect, it } from "vitest";
import i18next from "i18next";
import type { Edge } from "@xyflow/react";
import { labelEdges } from "./edgeLabels";
import "../../i18n";

describe("labelEdges", () => {
  it("names the joined nodes for dependency and DAG endpoint edges", () => {
    const titles = new Map([
      ["a", "Alpha"],
      ["b", "Beta"],
    ]);
    const edges: Edge[] = [
      { id: "__start_a", source: "__dag_start__", target: "a" },
      { id: "d1", source: "a", target: "b" },
      { id: "__end_b", source: "b", target: "__dag_end__" },
    ];

    expect(labelEdges(edges, titles, i18next.t).map((e) => e.ariaLabel)).toEqual([
      i18next.t("graph.edge.startTo", { title: "Alpha" }),
      i18next.t("graph.edge.link", { source: "Alpha", target: "Beta" }),
      i18next.t("graph.edge.toEnd", { title: "Beta" }),
    ]);
  });
});
