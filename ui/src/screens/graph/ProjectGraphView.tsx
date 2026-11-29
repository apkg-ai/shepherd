import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { ReactFlow, ReactFlowProvider, useReactFlow } from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import type {
  NodeChange,
  NodeSelectionChange,
  EdgeChange,
  EdgeSelectionChange,
} from "@xyflow/react";
import { useGetGoalGraph } from "../../api/generated/goals/goals";
import { useAllGoals } from "../../lib/paging";
import type { Dependency } from "../../api/generated/model/dependency";
import type { GraphNodesItem } from "../../api/generated/model/graphNodesItem";
import { DAG_START_ID, DAG_END_ID } from "../../lib/graphLayout";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { GraphNode } from "./GraphNode";
import { GoalGroupNode } from "./GoalGroupNode";
import { DagEndpointNode } from "./DagEndpointNode";
import { GraphSidePanel } from "./GraphSidePanel";
import { GraphToolbar } from "./GraphToolbar";
import { GraphActions } from "./GraphActions";
import { TabsView } from "./TabsView";
import { useProjectLayout } from "./useProjectLayout";
import { useOnScreenEdges } from "../../lib/onScreenEdges";
import { labelEdges } from "./edgeLabels";
import styles from "./ProjectGraphView.module.css";
import type { ReactNode } from "react";

const nodeTypes = { graphNode: GraphNode, goalGroup: GoalGroupNode, dagEndpoint: DagEndpointNode };

interface ProjectGraphViewProps {
  projectId: string;
  listContent: ReactNode;
}

export function ProjectGraphView(props: ProjectGraphViewProps) {
  return (
    <ReactFlowProvider>
      <ProjectGraphViewInner {...props} />
    </ReactFlowProvider>
  );
}

function ProjectGraphViewInner({ projectId, listContent }: ProjectGraphViewProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { fitView, zoomIn, zoomOut } = useReactFlow();
  const sidePanelRef = useRef<HTMLElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);

  const [viewMode, setViewMode] = useState<"graph" | "list" | "table">("graph");
  const [hideCompleted, setHideCompleted] = useState(false);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [chosenGoalId, setExpandedGoalId] = useState<string | null>(null);
  const [addDialogOpen, setAddDialogOpen] = useState(false);
  const [removeEdge, setRemoveEdge] = useState<{
    dependencyId: string;
    revision: number;
    dependentTitle: string;
    prerequisiteTitle: string;
  } | null>(null);

  const goalsQuery = useAllGoals(projectId);
  const goals = goalsQuery.data;
  // Hiding completed goals also collapses a completed one that was expanded.
  const expandedGoalId =
    hideCompleted && goals?.find((g) => g.id === chosenGoalId)?.completed ? null : chosenGoalId;

  const visibleGoals = useMemo(
    () => (goals ?? []).filter((g) => !hideCompleted || !g.completed),
    [goals, hideCompleted],
  );

  // Fetch graph only for the expanded goal
  const expandedGoalGraphQuery = useGetGoalGraph(projectId, expandedGoalId ?? "", {
    query: { enabled: expandedGoalId !== null },
  });
  const expandedGraph = expandedGoalGraphQuery.data;
  const { refetch } = expandedGoalGraphQuery;

  const allEpicNodes = useMemo(() => expandedGraph?.nodes ?? [], [expandedGraph]);
  const allDependencies = useMemo(() => expandedGraph?.dependencies ?? [], [expandedGraph]);

  /* v8 ignore start -- callbacks only exercised with React Flow; covered by E2E */
  const handleToggleGoal = useCallback((goalId: string) => {
    setExpandedGoalId((prev) => (prev === goalId ? null : goalId));
    setSelectedNodeId(null);
    setAddDialogOpen(false);
    setRemoveEdge(null);
  }, []);

  const layout = useProjectLayout(visibleGoals, expandedGoalId, expandedGraph, handleToggleGoal);

  // Derived from the actual node list so a collapsed goal or failed refetch
  // clears the side panel without a state-reset effect.
  const selection = selectedNodeId
    ? (allEpicNodes.find((n) => n.id === selectedNodeId)?.id ?? null)
    : null;

  const neighbors = useMemo(() => {
    if (!selection) return new Set<string>();
    const ids = new Set<string>();
    for (const dep of allDependencies) {
      if (dep.prerequisite_id === selection) ids.add(dep.dependent_id);
      if (dep.dependent_id === selection) ids.add(dep.prerequisite_id);
    }
    return ids;
  }, [selection, allDependencies]);

  const rfNodes = useMemo(() => {
    const freshData = new Map(allEpicNodes.map((n) => [n.id, n]));
    return layout.nodes.map((n) => {
      if (n.type === "goalGroup" || n.type === "dagEndpoint") return n;
      const data = freshData.get(n.id) ?? (n.data as GraphNodesItem);
      return {
        ...n,
        ariaLabel: t("graph.node.label", {
          title: data.title,
          status: t(`common.status.${data.status}`),
        }),
        data: {
          ...data,
          typeIcon: "\u{1F3D7}\u{FE0F}",
          selected: n.id === selection,
          dimmed: selection !== null && n.id !== selection && !neighbors.has(n.id),
          expandable: false,
          expanded: false,
          nodeId: n.id,
        },
      };
    });
  }, [layout.nodes, allEpicNodes, selection, neighbors, t]);

  const rfEdges = layout.edges;

  const labeledEdges = useMemo(() => {
    const titles = new Map([...visibleGoals, ...allEpicNodes].map((n) => [n.id, n.title]));
    return labelEdges(rfEdges, titles, t);
  }, [rfEdges, visibleGoals, allEpicNodes, t]);
  const onScreenEdges = useOnScreenEdges(labeledEdges);

  /* v8 ignore start -- React Flow canvas callbacks; covered by E2E */
  // React Flow routes both pointer clicks and Enter/Space selection through
  // the same select changes; nodes are fully controlled, so selection is
  // tracked here rather than in React Flow's store.
  const onNodesChange = useCallback(
    (changes: NodeChange[]) => {
      const picked = changes.find(
        (c): c is NodeSelectionChange => c.type === "select" && c.selected,
      );
      if (!picked) return;
      const nodeType = layout.nodes.find((n) => n.id === picked.id)?.type;
      if (nodeType === "goalGroup" || nodeType === "dagEndpoint") return;
      if (selectedNodeId === null) {
        openerRef.current = document.activeElement as HTMLElement | null;
      }
      setSelectedNodeId(picked.id);
      setTimeout(() => sidePanelRef.current?.focus(), 0);
    },
    [selectedNodeId, layout.nodes],
  );

  const onEdgesChange = useCallback(
    (changes: EdgeChange[]) => {
      const picked = changes.find(
        (c): c is EdgeSelectionChange =>
          c.type === "select" && c.selected && !c.id.startsWith("__"),
      );
      if (!picked) return;
      const edge = rfEdges.find((e) => e.id === picked.id);
      if (!edge) return;
      const prereq = allEpicNodes.find((n) => n.id === edge.source);
      const dep = allEpicNodes.find((n) => n.id === edge.target);
      if (!prereq || !dep) return;
      setRemoveEdge({
        dependencyId: picked.id,
        revision: (edge.data as unknown as Dependency).revision,
        prerequisiteTitle: prereq.title,
        dependentTitle: dep.title,
      });
    },
    [rfEdges, allEpicNodes],
  );

  const onNodeDoubleClick = useCallback(
    (_event: React.MouseEvent, node: { id: string; type?: string }) => {
      if (node.id === DAG_START_ID || node.id === DAG_END_ID) return;
      if (node.type === "goalGroup") {
        void navigate(`/projects/${projectId}/goals/${node.id}`);
      } else {
        void navigate(`/projects/${projectId}/epics/${node.id}`);
      }
    },
    [navigate, projectId],
  );

  const handleClosePanel = useCallback(() => {
    setSelectedNodeId(null);
    openerRef.current?.focus();
    openerRef.current = null;
  }, []);

  const onPaneClick = useCallback(() => handleClosePanel(), [handleClosePanel]);
  const handleFit = useCallback(() => void fitView({ duration: 200 }), [fitView]);
  const handleZoomIn = useCallback(() => void zoomIn({ duration: 200 }), [zoomIn]);
  const handleZoomOut = useCallback(() => void zoomOut({ duration: 200 }), [zoomOut]);

  const handleMutationSuccess = useCallback(() => {
    void refetch();
  }, [refetch]);
  /* v8 ignore stop */

  // Graph -> list, list -> graph, table -> list (matching the button label in each mode).
  const handleToggleView = useCallback(
    () => setViewMode((v) => (v === "list" ? "graph" : "list")),
    [],
  );

  const handleToggleTable = useCallback(
    () => setViewMode((v) => (v === "table" ? "graph" : "table")),
    [],
  );

  const handleToggleHideCompleted = useCallback(() => setHideCompleted((v) => !v), []);

  const handleAddDependency = useCallback(() => setAddDialogOpen(true), []);

  const selectedNode = selection ? (allEpicNodes.find((n) => n.id === selection) ?? null) : null;

  useEffect(() => {
    if (expandedGoalId === null) return;
    const timer = setTimeout(() => fitView({ duration: 200 }), 50);
    return () => clearTimeout(timer);
  }, [expandedGoalId, fitView]);
  /* v8 ignore stop */

  if (goalsQuery.isPending && viewMode === "graph") {
    return <LoadingState />;
  }

  if (goalsQuery.isError && viewMode === "graph") {
    return (
      <>
        <ErrorState error={goalsQuery.error} onRetry={() => void goalsQuery.refetch()} />
        {listContent}
      </>
    );
  }

  const toolbarProps = {
    hasSelection: selection !== null,
    onFit: handleFit,
    onZoomIn: handleZoomIn,
    onZoomOut: handleZoomOut,
    onAddDependency: handleAddDependency,
    viewMode: viewMode as "graph" | "list" | "table",
    onToggleView: handleToggleView,
    onToggleTable: handleToggleTable,
    hideCompleted,
    onToggleHideCompleted: handleToggleHideCompleted,
  };

  return (
    <>
      {viewMode === "table" ? (
        <>
          <GraphToolbar {...toolbarProps} />
          <TabsView projectId={projectId} hideCompleted={hideCompleted} />
        </>
      ) : viewMode === "list" ? (
        <>
          <GraphToolbar {...toolbarProps} />
          {listContent}
        </>
      ) : !visibleGoals.length ? (
        <>
          <GraphToolbar {...toolbarProps} />
          <EmptyState title={t("graph.state.empty")} icon="🔗" />
        </>
      ) : (
        <>
          {expandedGoalId && expandedGoalGraphQuery.isError ? (
            <div className={styles.expansionError}>
              <ErrorState
                error={expandedGoalGraphQuery.error}
                onRetry={() => void expandedGoalGraphQuery.refetch()}
              />
              <Link to={`/projects/${projectId}/goals/${expandedGoalId}`}>
                {t("graph.state.openGoalList")}
              </Link>
            </div>
          ) : null}
          <div className={styles.canvas}>
            <GraphToolbar {...toolbarProps} floating />
            <div className={styles.flow} data-testid="graph-canvas">
              <ReactFlow
                nodes={rfNodes}
                edges={onScreenEdges}
                nodeTypes={nodeTypes}
                aria-label={t("graph.canvas.label")}
                onNodesChange={onNodesChange}
                onNodeDoubleClick={onNodeDoubleClick}
                onPaneClick={onPaneClick}
                onEdgesChange={onEdgesChange}
                fitView
                onlyRenderVisibleElements
                nodesDraggable={false}
                nodesConnectable={false}
                zoomOnDoubleClick={false}
                minZoom={0.1}
                maxZoom={2}
                proOptions={{ hideAttribution: true }}
              />
            </div>
            {selectedNode && (
              <GraphSidePanel
                ref={sidePanelRef}
                node={selectedNode}
                level="epic"
                projectId={projectId}
                onClose={handleClosePanel}
              />
            )}
          </div>
        </>
      )}

      {expandedGoalId && (
        <GraphActions
          projectId={projectId}
          level="epic"
          nodes={expandedGraph?.nodes ?? []}
          selectedNodeId={selection}
          addDialogOpen={addDialogOpen}
          onAddDialogClose={() => setAddDialogOpen(false)}
          removeEdge={removeEdge}
          onRemoveDialogClose={() => setRemoveEdge(null)}
          onSuccess={handleMutationSuccess}
        />
      )}
    </>
  );
}
