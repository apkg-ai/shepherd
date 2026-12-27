import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { Layers, ListTodo } from "lucide-react";
import {
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type OnMoveEnd,
  type Viewport,
  type Edge,
  type EdgeChangeset,
  type NodeChangeset,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import type { UseQueryResult } from "@tanstack/react-query";
import type { Dependency } from "../../api/generated/model/dependency";
import type { Graph } from "../../api/generated/model/graph";
import type { GraphNodesItem } from "../../api/generated/model/graphNodesItem";
import type { Problem } from "../../api/generated/model/problem";
import { isShepherdError, errorSlug } from "../../api/problem";
import {
  addDagEndpoints,
  dependencyEdge,
  graphNode,
  layoutBox,
  placeEdges,
  placeNodes,
  DAG_START_ID,
  DAG_END_ID,
} from "../../lib/graphLayout";
import { useGraphLayout } from "../../lib/useGraphLayout";
import { useOnScreenEdges } from "../../lib/onScreenEdges";
import { useSearchParam } from "../../lib/useSearchParam";
import { labelEdges } from "./edgeLabels";
import { Segmented } from "../../components/Segmented";
import { ErrorState, LoadingState } from "../../components/states";
import { GraphNode, type GraphNodeType } from "./GraphNode";
import { DagEndpointNode } from "./DagEndpointNode";
import { GraphSidePanel } from "./GraphSidePanel";
import { GraphToolbar } from "./GraphToolbar";
import { GraphActions } from "./GraphActions";
import styles from "./GraphScreen.module.css";
import viewBarStyles from "../../components/ViewBar.module.css";
import type { ReactNode } from "react";

const nodeTypes = { graphNode: GraphNode, dagEndpoint: DagEndpointNode };

const MAX_VIEWPORT_CACHE = 50;
const viewportCache = new Map<string, Viewport>();

const VIEWS = ["graph", "cards"] as const;
type View = (typeof VIEWS)[number];

interface GraphScreenProps {
  projectId: string;
  level: "epic" | "task";
  scopeId: string;
  graphQuery: UseQueryResult<Graph, Problem>;
  detailPath: (nodeId: string) => string;
  listContent: ReactNode;
}

export function GraphScreen(props: GraphScreenProps) {
  return (
    <ReactFlowProvider>
      <GraphScreenInner {...props} />
    </ReactFlowProvider>
  );
}

function GraphScreenInner({
  projectId,
  level,
  scopeId,
  graphQuery,
  detailPath,
  listContent,
}: GraphScreenProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { fitView, zoomIn, zoomOut } = useReactFlow();
  const sidePanelRef = useRef<HTMLElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);

  const [view, setView] = useSearchParam<View>("view", VIEWS, "graph");
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [addDialogOpen, setAddDialogOpen] = useState(false);
  const [removeEdge, setRemoveEdge] = useState<{
    dependencyId: string;
    revision: number;
    dependentTitle: string;
    prerequisiteTitle: string;
  } | null>(null);

  const { refetch } = graphQuery;

  const isTooLarge =
    graphQuery.isError &&
    isShepherdError(graphQuery.error) &&
    errorSlug(graphQuery.error) === "graph_too_large";

  const cacheKey = `${level}:${scopeId}`;

  const graphData = graphQuery.data;
  const nodes = useMemo(() => graphData?.nodes ?? [], [graphData]);
  const dependencies = useMemo(() => graphData?.dependencies ?? [], [graphData]);

  // Edges follow every refetch: a recreated dependency keeps its endpoints but not its id or revision.
  const graph = useMemo(
    () => addDagEndpoints(nodes.map(graphNode), dependencies.map(dependencyEdge)),
    [nodes, dependencies],
  );
  const boxes = useMemo(() => graph.nodes.map(layoutBox), [graph]);
  const positions = useGraphLayout(cacheKey, boxes, graph.edges);
  const laidOutNodes = useMemo(
    () => (positions ? placeNodes(graph.nodes, positions) : []),
    [graph, positions],
  );

  // Derived from the actual node list so a refetch that drops the selected node
  // collapses the panel without a state-reset effect.
  const selection = selectedNodeId
    ? (nodes.find((n) => n.id === selectedNodeId)?.id ?? null)
    : null;

  const neighbors = useMemo(() => {
    if (!selection) return new Set<string>();
    /* v8 ignore start -- selection requires React Flow canvas click; covered by E2E */
    const ids = new Set<string>();
    for (const dep of dependencies) {
      if (dep.prerequisite_id === selection) ids.add(dep.dependent_id);
      if (dep.dependent_id === selection) ids.add(dep.prerequisite_id);
    }
    return ids;
    /* v8 ignore stop */
  }, [selection, dependencies]);

  const handleNodeExpand = useCallback(
    (nodeId: string) => void navigate(detailPath(nodeId)),
    [navigate, detailPath],
  );

  const rfNodes = useMemo(() => {
    const freshData = new Map(nodes.map((n) => [n.id, n]));
    return laidOutNodes.map((n) => {
      if (n.type === "dagEndpoint") return n;
      const data = freshData.get(n.id) ?? n.data;
      return {
        ...n,
        ariaLabel: t("graph.node.label", {
          title: (data as GraphNodesItem).title,
          status: t(`common.status.${(data as GraphNodesItem).status}`),
        }),
        data: {
          ...data,
          typeIcon: level === "epic" ? <Layers size={14} /> : <ListTodo size={14} />,
          unit: "task" as const,
          selected: n.id === selection,
          dimmed: selection !== null && n.id !== selection && !neighbors.has(n.id),
          expandable: (data as GraphNodesItem).counts?.total > 0,
          expanded: false,
          onToggleExpand: handleNodeExpand,
          nodeId: n.id,
        },
      };
    }) as GraphNodeType[];
  }, [laidOutNodes, nodes, selection, neighbors, t, level, handleNodeExpand]);

  const rfEdges = useMemo(
    () => (positions ? placeEdges(graph.edges, positions) : []),
    [graph, positions],
  );

  const labeledEdges = useMemo(
    () => labelEdges(rfEdges, new Map(nodes.map((n) => [n.id, n.title])), t),
    [rfEdges, nodes, t],
  );

  const onScreenEdges = useOnScreenEdges(labeledEdges);

  const cachedViewport = viewportCache.get(cacheKey);

  /* v8 ignore start -- LRU promotion; covered by E2E */
  useEffect(() => {
    if (cachedViewport) {
      viewportCache.delete(cacheKey);
      viewportCache.set(cacheKey, cachedViewport);
    }
  }, [cacheKey, cachedViewport]);
  /* v8 ignore stop */

  /* v8 ignore start -- React Flow canvas callbacks; covered by E2E */
  // React Flow routes both pointer clicks and Enter/Space selection through
  // the same select changes; nodes are fully controlled, so selection is
  // tracked here rather than in React Flow's store.
  const onNodesChange = useCallback(
    (changes: NodeChangeset<GraphNodeType>) => {
      const picked = changes.getByType("select").find((c) => c.selected);
      if (!picked) return;
      if (laidOutNodes.find((n) => n.id === picked.id)?.type === "dagEndpoint") return;
      if (selectedNodeId === null) {
        openerRef.current = document.activeElement as HTMLElement | null;
      }
      setSelectedNodeId(picked.id);
      setTimeout(() => sidePanelRef.current?.focus(), 0);
    },
    [selectedNodeId, laidOutNodes],
  );

  const onEdgesChange = useCallback(
    (changes: EdgeChangeset<Edge>) => {
      const picked = changes.getByType("select").find((c) => c.selected && !c.id.startsWith("__"));
      if (!picked) return;
      const edge = rfEdges.find((e) => e.id === picked.id);
      if (!edge) return;
      const prereq = nodes.find((n) => n.id === edge.source);
      const dep = nodes.find((n) => n.id === edge.target);
      if (!prereq || !dep) return;
      setRemoveEdge({
        dependencyId: picked.id,
        revision: (edge.data as unknown as Dependency).revision,
        prerequisiteTitle: prereq.title,
        dependentTitle: dep.title,
      });
    },
    [rfEdges, nodes],
  );

  const onNodeDoubleClick = useCallback(
    (_event: React.MouseEvent, node: { id: string }) => {
      if (node.id === DAG_START_ID || node.id === DAG_END_ID) return;
      void navigate(detailPath(node.id));
    },
    [navigate, detailPath],
  );

  const handleClosePanel = useCallback(() => {
    setSelectedNodeId(null);
    openerRef.current?.focus();
    openerRef.current = null;
  }, []);

  const onPaneClick = useCallback(() => handleClosePanel(), [handleClosePanel]);

  const onMoveEnd: OnMoveEnd = useCallback(
    (_event, viewport) => {
      viewportCache.set(cacheKey, viewport);
      if (viewportCache.size > MAX_VIEWPORT_CACHE) {
        const oldest = viewportCache.keys().next().value!;
        viewportCache.delete(oldest);
      }
    },
    [cacheKey],
  );

  const handleFit = useCallback(() => void fitView({ duration: 200 }), [fitView]);
  const handleZoomIn = useCallback(() => void zoomIn({ duration: 200 }), [zoomIn]);
  const handleZoomOut = useCallback(() => void zoomOut({ duration: 200 }), [zoomOut]);

  const handleResetLayout = useCallback(() => {
    viewportCache.delete(cacheKey);
    void fitView({ duration: 200 });
  }, [cacheKey, fitView]);
  /* v8 ignore stop */

  const handleAddDependency = useCallback(() => setAddDialogOpen(true), []);

  /* v8 ignore start -- mutation callback; covered by E2E */
  const handleMutationSuccess = useCallback(() => {
    void refetch();
  }, [refetch]);
  /* v8 ignore stop */

  const selectedNode = selection ? (nodes.find((n) => n.id === selection) ?? null) : null;

  if (graphQuery.isPending && view === "graph") {
    /* v8 ignore next -- loading flash; covered by E2E */
    return <LoadingState />;
  }

  // Above both views, so the page layout does not jump between states.
  const viewSwitch = (
    <div className={viewBarStyles.viewBar}>
      <Segmented
        label={t("common.view.label")}
        showLabel
        options={VIEWS.map((value) => ({ value, label: t(`common.view.${value}`) }))}
        value={view}
        onChange={setView}
      />
    </div>
  );

  const actions = (
    <GraphActions
      projectId={projectId}
      level={level}
      nodes={nodes}
      selectedNodeId={selection}
      addDialogOpen={addDialogOpen}
      /* v8 ignore start -- dialog callbacks; covered by E2E */
      onAddDialogClose={() => setAddDialogOpen(false)}
      removeEdge={removeEdge}
      onRemoveDialogClose={() => setRemoveEdge(null)}
      /* v8 ignore stop */
      onSuccess={handleMutationSuccess}
    />
  );

  if (view === "cards") {
    return (
      <>
        {viewSwitch}
        {listContent}
        {actions}
      </>
    );
  }

  if (isTooLarge) {
    return (
      <>
        {viewSwitch}
        <div role="alert" className={styles.tooLarge}>
          {t("graph.state.tooLarge")}
        </div>
        {listContent}
      </>
    );
  }

  if (graphQuery.isLoadingError) {
    return (
      <>
        {viewSwitch}
        <ErrorState error={graphQuery.error} onRetry={() => void graphQuery.refetch()} />
        {listContent}
      </>
    );
  }

  const toolbarProps = {
    hasSelection: selection !== null,
    onFit: handleFit,
    onZoomIn: handleZoomIn,
    onZoomOut: handleZoomOut,
    onResetLayout: handleResetLayout,
    onAddDependency: handleAddDependency,
  };

  return (
    <>
      {viewSwitch}
      {!positions ? (
        <>
          <p role="status" className={styles.layingOut}>
            {t("graph.state.layingOut")}
          </p>
          {listContent}
        </>
      ) : (
        <div className={styles.canvas}>
          <GraphToolbar {...toolbarProps} />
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
              onMoveEnd={onMoveEnd}
              defaultViewport={cachedViewport}
              fitView={!cachedViewport}
              onlyRenderVisibleElements
              nodesDraggable={false}
              nodesConnectable={false}
              zoomOnDoubleClick={false}
              minZoom={0.1}
              maxZoom={2}
              proOptions={{ hideAttribution: true }}
            />
          </div>
          <GraphSidePanel
            ref={sidePanelRef}
            node={selectedNode}
            level={level}
            projectId={projectId}
            onClose={handleClosePanel}
          />
        </div>
      )}
      {actions}
    </>
  );
}
