import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { Edge, Node } from "@xyflow/react";
import type { Goal } from "../../api/generated/model/goal";
import type { Graph } from "../../api/generated/model/graph";
import {
  addDagEndpoints,
  dependencyEdge,
  graphNode,
  layoutBox,
  layoutNodes,
  placeEdges,
  placeNodes,
  NODE_HEIGHT,
  NODE_WIDTH,
} from "../../lib/graphLayout";
import { useGraphLayout } from "../../lib/useGraphLayout";

const EPIC_PADDING = 20;
const EPIC_HEADER_HEIGHT = 68;

function bounds(nodes: Node[]) {
  if (nodes.length === 0) return null;
  const xs = nodes.map((n) => n.position.x);
  const ys = nodes.map((n) => n.position.y);
  const minX = Math.min(...xs);
  const minY = Math.min(...ys);
  return {
    minX,
    minY,
    width: Math.max(...xs) + NODE_WIDTH - minX,
    height: Math.max(...ys) + NODE_HEIGHT - minY,
  };
}

/**
 * Goals as a DAG, the expanded one sized to contain its epic graph. That graph can be large, so it
 * lays out through useGraphLayout and the goal keeps its collapsed size until positions land.
 */
export function useProjectLayout(
  goals: Goal[],
  expandedGoalId: string | null,
  expandedGraph: Graph | undefined,
  onToggleGoal: (goalId: string) => void,
): { nodes: Node[]; edges: Edge[] } {
  const { t } = useTranslation();
  const epicGraph = useMemo(
    () => ({
      nodes: (expandedGraph?.nodes ?? []).map(graphNode),
      edges: (expandedGraph?.dependencies ?? []).map(dependencyEdge),
    }),
    [expandedGraph],
  );
  const epicBoxes = useMemo(() => epicGraph.nodes.map(layoutBox), [epicGraph]);
  const epicPositions = useGraphLayout(`goal:${expandedGoalId}`, epicBoxes, epicGraph.edges);

  return useMemo(() => {
    if (goals.length === 0) return { nodes: [], edges: [] };
    const placed = expandedGoalId && epicPositions;
    const epicNodes = placed ? placeNodes(epicGraph.nodes, epicPositions) : [];
    const epicEdges = placed ? placeEdges(epicGraph.edges, epicPositions) : [];
    const box = bounds(epicNodes);

    const goalNodes: Node[] = goals.map((goal) => {
      const expanded = goal.id === expandedGoalId;
      return {
        id: goal.id,
        type: "goalGroup",
        position: { x: 0, y: 0 },
        ariaLabel: t("graph.group.label", { title: goal.title }),
        data: {
          title: goal.title,
          completed: goal.completed,
          epicCounts: goal.epic_counts,
          expanded,
          onToggleExpand: onToggleGoal,
          goalId: goal.id,
        },
        style: {
          width: expanded && box ? Math.max(NODE_WIDTH, box.width + EPIC_PADDING * 2) : NODE_WIDTH,
          height: expanded && box ? EPIC_HEADER_HEIGHT + box.height + EPIC_PADDING : NODE_HEIGHT,
        },
      };
    });

    const withEndpoints = addDagEndpoints(goalNodes, []);
    const nodes = layoutNodes(withEndpoints.nodes, withEndpoints.edges);
    for (const n of epicNodes) {
      nodes.push({
        ...n,
        parentId: expandedGoalId!,
        extent: "parent" as const,
        position: {
          x: n.position.x - box!.minX + EPIC_PADDING,
          y: n.position.y - box!.minY + EPIC_HEADER_HEIGHT,
        },
      });
    }
    return { nodes, edges: [...withEndpoints.edges, ...epicEdges] };
  }, [goals, expandedGoalId, epicGraph, epicPositions, onToggleGoal, t]);
}
