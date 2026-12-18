"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import StatusBadge from "@/components/ui/StatusBadge";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { TablerIcon, type TablerIconName } from "@/components/ui/Icon";
import type { GraphEdgeDto } from "@/lib/hub/bindings/GraphEdgeDto";
import type { GraphNodeDto } from "@/lib/hub/bindings/GraphNodeDto";
import type { IconDto } from "@/lib/hub/bindings/IconDto";
import type { PathTraceDto } from "@/lib/hub/bindings/PathTraceDto";
import { hub, HubError } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import {
  boundsOf,
  centerOn,
  createCamera,
  fitToBounds,
  panBy,
  screenToWorld,
  worldToScreen,
  zoomAt,
} from "@/lib/canvas/camera";
import { autoLayout, defaultPorts } from "@/lib/canvas/laneLayout";
import { isNodeVisibleAtZoom, zoomLevelFor, zoomLevelLabel } from "@/lib/canvas/lod";
import {
  hitTestPolyline,
  pointInRect,
} from "@/lib/canvas/spatial";
import {
  nudgeSegment,
  routeEdges,
  type RoutedEdge,
} from "@/lib/canvas/orthogonalRouter";
import {
  LANE_ORDER,
  nodeRect,
  type Camera,
  type CanvasEdge,
  type CanvasMode,
  type CanvasNode,
  type CanvasViolation,
  type GraphKind,
  type Point,
  type PortSide,
  type ZoomLevel,
} from "@/lib/canvas/types";
import type { LocalTrace } from "@/lib/canvas/pathTracer";
import { IconTextureCache } from "@/lib/canvas/iconTexture";
import { CanvasRenderer, type RenderInput } from "@/lib/canvas/webgl/renderer";
import CanvasInspector, { type TraceDirection } from "./CanvasInspector";
import {
  AIDesignDrawer,
  ChangeOrderDialog,
  IconPickerPanel,
  type ChangeOrderState,
} from "./CanvasPanels";

type CanvasTool = "select" | "pan" | "box" | "connect" | "trace";

const TOOLS: Array<{ id: CanvasTool; icon: TablerIconName; label: string }> = [
  { id: "select", icon: "pointer", label: "Select" },
  { id: "pan", icon: "hand-grab", label: "Pan" },
  { id: "box", icon: "box", label: "Add System Box" },
  { id: "connect", icon: "route-2", label: "Connect" },
  { id: "trace", icon: "focus-2", label: "Path Trace" },
];

const MODES: Array<{ id: CanvasMode; label: string }> = [
  { id: "blueprint", label: "Plan" },
  { id: "live", label: "Live Map" },
  { id: "overlay", label: "Overlay" },
];

const LOD_LEVELS: Array<{ level: ZoomLevel; short: string; zoom: number }> = [
  { level: 0, short: "Z0", zoom: 0.28 },
  { level: 1, short: "Z1", zoom: 0.58 },
  { level: 2, short: "Z2", zoom: 1.0 },
  { level: 3, short: "Z3", zoom: 1.65 },
];

function toCanvasNode(node: GraphNodeDto, kind: GraphKind): CanvasNode {
  const level = Math.max(0, Math.min(3, Math.trunc(node.zoom_level))) as ZoomLevel;
  return {
    id: node.id,
    graph_kind: kind,
    node_type: node.node_type,
    label: node.label,
    parent_id: node.parent_id,
    path: node.path,
    plan_task_id: node.plan_task_id,
    x: node.x,
    y: node.y,
    w: node.w,
    h: node.h,
    status: node.status,
    zoom_level: level,
    lane: node.lane,
    icon_library: node.icon_library,
    icon_name: node.icon_name,
    icon_palette: node.icon_palette,
    pinned: node.pinned,
    mapped_state: node.mapped_state,
    blueprint_node_id: node.blueprint_node_id,
    path_globs_json: node.path_globs_json,
    contract_kind: node.contract_kind,
    agent_id: node.agent_id,
    phase_id: node.phase_id,
  };
}

function toCanvasEdges(edges: GraphEdgeDto[], kind: GraphKind): CanvasEdge[] {
  return edges.map((edge) => ({
    id: edge.id,
    graph_kind: kind,
    source_id: edge.source_id,
    target_id: edge.target_id,
    edge_type: edge.edge_type,
    label: edge.label,
    direction: edge.direction,
    source_port: edge.source_port as PortSide,
    target_port: edge.target_port as PortSide,
    waypoints_json: edge.waypoints_json,
    drift_status: edge.drift_status,
    evidence_paths_json: edge.evidence_paths_json,
  }));
}

function layoutScene(nodes: CanvasNode[]): CanvasNode[] {
  if (nodes.length === 0) return nodes;
  const needsLayout = nodes.some((node) => node.x === null || node.y === null);
  return needsLayout ? autoLayout(nodes, true) : nodes;
}

function laneFromWorldX(x: number): string {
  const step = 480;
  const index = Math.max(0, Math.min(LANE_ORDER.length - 1, Math.round((x + 28) / step)));
  return LANE_ORDER[index];
}

type DragState =
  | { type: "pan"; lastX: number; lastY: number; moved: boolean; clearOnClick: boolean }
  | {
      type: "node";
      id: string;
      kind: GraphKind;
      startClientX: number;
      startClientY: number;
      startNodeX: number;
      startNodeY: number;
      moved: boolean;
      locked: boolean;
    }
  | {
      type: "nudge";
      edgeId: string;
      kind: GraphKind;
      segmentIndex: number;
      startPoints: Point[];
      startWorld: Point;
      horizontal: boolean;
      moved: boolean;
    };

type DragOverride = { x: number; y: number; pending: boolean };

export default function CanvasPage({
  projectId,
}: {
  workspaceId?: string;
  projectId: string;
}) {
  const { theme: appTheme } = useHub();
  const [mode, setMode] = useState<CanvasMode>("blueprint");
  const [themeOverride, setThemeOverride] = useState<"light" | "dark" | null>(null);
  const themeName = themeOverride ?? appTheme;
  const [tool, setTool] = useState<CanvasTool>("select");
  const [camera, setCamera] = useState<Camera>(() => createCamera(1200, 720));
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [hoverId, setHoverId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [webglAvailable, setWebglAvailable] = useState(true);
  const [dragOverrides, setDragOverrides] = useState<Record<string, DragOverride>>({});
  const [connectFrom, setConnectFrom] = useState<string | null>(null);
  const [pointerWorld, setPointerWorld] = useState<Point | null>(null);
  const [traceDirection, setTraceDirection] = useState<TraceDirection>("downstream");
  const [traceReport, setTraceReport] = useState<PathTraceDto | null>(null);
  const [nudgePreview, setNudgePreview] = useState<{ edgeId: string; points: Point[] } | null>(null);
  const [rename, setRename] = useState<{ id: string; value: string } | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [pickerBusy, setPickerBusy] = useState(false);
  const [pickerError, setPickerError] = useState<string | null>(null);
  const [iconResults, setIconResults] = useState<IconDto[]>([]);
  const [icons, setIcons] = useState<Map<string, IconDto>>(() => new Map());
  const [iconTick, setIconTick] = useState(0);
  const [aiOpen, setAiOpen] = useState(false);
  const [changeOrder, setChangeOrder] = useState<ChangeOrderState | null>(null);
  const [changeOrderTarget, setChangeOrderTarget] = useState<{
    node: CanvasNode | null;
    violation: CanvasViolation | null;
  } | null>(null);
  const [changeOrderBusy, setChangeOrderBusy] = useState(false);

  const hostRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const rendererRef = useRef<CanvasRenderer | null>(null);
  const rafRef = useRef<number>(0);
  const renderInputRef = useRef<RenderInput | null>(null);
  const iconCacheRef = useRef(new IconTextureCache());
  const dragRef = useRef<DragState | null>(null);
  const fitKeyRef = useRef("");
  const fetchedIconsRef = useRef<Set<string>>(new Set());
  const renameInputRef = useRef<HTMLInputElement>(null);

  const blueprintQuery = useHubQuery(
    `canvas:${projectId}:blueprint`,
    () => hub.canvasGraphLoad(projectId, "blueprint"),
  );
  const liveQuery = useHubQuery(
    `canvas:${projectId}:live`,
    () => hub.canvasGraphLoad(projectId, "live"),
    { enabled: mode !== "blueprint" },
  );

  const blueprintNodes = useMemo(
    () => layoutScene((blueprintQuery.data?.nodes ?? []).map((node) => toCanvasNode(node, "blueprint"))),
    [blueprintQuery.data],
  );
  const liveNodes = useMemo(
    () => layoutScene((liveQuery.data?.nodes ?? []).map((node) => toCanvasNode(node, "live"))),
    [liveQuery.data],
  );
  const blueprintEdges = useMemo(
    () => toCanvasEdges(blueprintQuery.data?.edges ?? [], "blueprint"),
    [blueprintQuery.data],
  );
  const liveEdges = useMemo(
    () => toCanvasEdges(liveQuery.data?.edges ?? [], "live"),
    [liveQuery.data],
  );
  const planLocked = Boolean(blueprintQuery.data?.plan_locked);

  const renderNodes = useMemo(() => {
    const combined =
      mode === "blueprint"
        ? blueprintNodes
        : mode === "live"
          ? liveNodes
          : [...blueprintNodes, ...liveNodes];
    if (Object.keys(dragOverrides).length === 0) return combined;
    return combined.map((node) => {
      const override = dragOverrides[node.id];
      if (!override) return node;
      if (override.pending && node.x === override.x && node.y === override.y) return node;
      return { ...node, x: override.x, y: override.y };
    });
  }, [mode, blueprintNodes, liveNodes, dragOverrides]);

  const renderEdges = useMemo(
    () =>
      mode === "blueprint"
        ? blueprintEdges
        : mode === "live"
          ? liveEdges
          : [...blueprintEdges, ...liveEdges],
    [mode, blueprintEdges, liveEdges],
  );
  const routedEdges = useMemo(() => routeEdges(renderNodes, renderEdges), [renderNodes, renderEdges]);
  const displayRouted = useMemo(() => {
    if (!nudgePreview) return routedEdges;
    return routedEdges.map((routed) =>
      routed.id === nudgePreview.edgeId ? { ...routed, points: nudgePreview.points } : routed,
    );
  }, [routedEdges, nudgePreview]);
  const violations = useMemo<CanvasViolation[]>(() => {
    const blueprintViolations = (blueprintQuery.data?.violations ?? []) as CanvasViolation[];
    const liveViolations = (liveQuery.data?.violations ?? []) as CanvasViolation[];
    if (mode === "blueprint") return blueprintViolations;
    if (mode === "live") return liveViolations;
    return [...blueprintViolations, ...liveViolations];
  }, [mode, blueprintQuery.data, liveQuery.data]);

  const selectedNode = renderNodes.find((node) => node.id === selectedId) ?? null;
  const nodesById = useMemo(() => new Map(renderNodes.map((node) => [node.id, node])), [renderNodes]);
  const edgesById = useMemo(() => new Map(renderEdges.map((edge) => [edge.id, edge])), [renderEdges]);
  const localTrace = useMemo<LocalTrace | null>(() => {
    if (!traceReport) return null;
    return {
      visited: new Set(traceReport.visited_node_ids),
      edges: new Set(traceReport.traversed_edge_ids),
      hop: new Map(Object.entries(traceReport.hop_distance)),
      upstream: new Set(),
      downstream: new Set(),
    };
  }, [traceReport]);

  const selectedLocked = selectedNode?.graph_kind === "blueprint" && planLocked;
  const selectedEditable = Boolean(selectedNode && !selectedLocked);
  const zoom = zoomLevelFor(camera.zoom);
  const queryError = blueprintQuery.error ?? (mode !== "blueprint" ? liveQuery.error : null);
  const unmappedCount =
    mode === "blueprint"
      ? (blueprintQuery.data?.unmapped_count ?? 0)
      : (liveQuery.data?.unmapped_count ?? blueprintQuery.data?.unmapped_count ?? 0);

  function refreshScenes() {
    blueprintQuery.refresh();
    liveQuery.refresh();
  }

  async function perform(action: () => Promise<unknown>): Promise<boolean> {
    setBusy(true);
    setError(null);
    try {
      await action();
      refreshScenes();
      return true;
    } catch (caught) {
      const hubError = HubError.from(caught);
      setError(hubError.message);
      return false;
    } finally {
      setBusy(false);
    }
  }

  // WebGL2 renderer lifecycle (pure WebGL viewport; no Canvas2D composite, no SVG/DOM nodes).
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const renderer = new CanvasRenderer(canvas);
    rendererRef.current = renderer;
    setWebglAvailable(renderer.available);
    return () => {
      if (rafRef.current !== 0) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = 0;
      }
      renderer.dispose();
      rendererRef.current = null;
    };
  }, []);

  // Viewport size tracking.
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const update = () => {
      const rect = host.getBoundingClientRect();
      const viewportWidth = Math.max(320, Math.round(rect.width) || 1200);
      const viewportHeight = Math.max(240, Math.round(rect.height) || 720);
      setCamera((current) =>
        current.viewportWidth === viewportWidth && current.viewportHeight === viewportHeight
          ? current
          : { ...current, viewportWidth, viewportHeight },
      );
    };
    update();
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(update);
      observer.observe(host);
    } else if (typeof window !== "undefined") {
      window.addEventListener("resize", update);
    }
    return () => {
      observer?.disconnect();
      if (typeof window !== "undefined") window.removeEventListener("resize", update);
    };
  }, []);

  // Native wheel listener so zoom can call preventDefault.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const rect = canvas.getBoundingClientRect();
      const point = { x: event.clientX - rect.left, y: event.clientY - rect.top };
      const factor = event.deltaY < 0 ? 1.12 : 1 / 1.12;
      setCamera((current) => zoomAt(current, point, factor));
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", onWheel);
  }, []);

  // Fit once per project + mode when nodes first arrive.
  useEffect(() => {
    if (renderNodes.length === 0) return;
    const key = `${projectId}:${mode}`;
    if (fitKeyRef.current === key) return;
    fitKeyRef.current = key;
    const bounds = boundsOf(renderNodes.map((node) => nodeRect(node)));
    setCamera((current) => fitToBounds(bounds, current.viewportWidth, current.viewportHeight, 84));
  }, [projectId, mode, renderNodes]);

  // Preload SVG bodies for node icons referenced by the visible scene.
  useEffect(() => {
    const pending: Array<{ key: string; library: string; name: string }> = [];
    for (const node of renderNodes) {
      if (!node.icon_library || !node.icon_name) continue;
      const key = `${node.icon_library}:${node.icon_name}`;
      if (fetchedIconsRef.current.has(key)) continue;
      pending.push({ key, library: node.icon_library, name: node.icon_name });
    }
    if (pending.length === 0) return;
    for (const item of pending) fetchedIconsRef.current.add(item.key);
    let cancelled = false;
    void (async () => {
      for (const item of pending) {
        try {
          const icon = await hub.canvasIconFetch(item.library, item.name);
          if (cancelled) return;
          setIcons((current) => {
            const next = new Map(current);
            next.set(item.key, icon);
            return next;
          });
        } catch {
          // Missing icon metadata falls back to the text-only box.
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [renderNodes]);

  useEffect(() => {
    if (rename) renameInputRef.current?.select();
  }, [rename]);

  // Coalesced RAF render: never cancel a pending frame during fast mouse drags.
  useEffect(() => {
    const renderer = rendererRef.current;
    if (!renderer || !webglAvailable) return;
    const connectSource = connectFrom ? nodesById.get(connectFrom) : null;
    let connecting: { from: Point; to: Point } | null = null;
    if (connectSource && pointerWorld) {
      const rect = nodeRect(connectSource);
      connecting = {
        from: { x: rect.x + rect.w / 2, y: rect.y + rect.h / 2 },
        to: pointerWorld,
      };
    }
    renderInputRef.current = {
      mode,
      camera,
      themeName,
      nodes: renderNodes,
      edges: renderEdges,
      routed: displayRouted,
      violations,
      selectedId,
      hoverId,
      trace: localTrace,
      icons,
      iconCache: iconCacheRef.current,
      onIconReady: () => setIconTick((tick) => tick + 1),
      connecting,
    };
    if (rafRef.current !== 0) return;
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = 0;
      const latest = renderInputRef.current;
      if (latest) rendererRef.current?.render(latest);
    });
  }, [
    mode,
    camera,
    themeName,
    renderNodes,
    renderEdges,
    displayRouted,
    violations,
    selectedId,
    hoverId,
    localTrace,
    icons,
    iconTick,
    connectFrom,
    pointerWorld,
    webglAvailable,
    nodesById,
  ]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable)
      ) {
        return;
      }
      if (event.key === "Escape") {
        setTool("select");
        setConnectFrom(null);
        setRename(null);
        setChangeOrder(null);
        setPickerOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  function fitNow() {
    if (renderNodes.length === 0) {
      setCamera((current) => ({ ...current, x: 0, y: 0, zoom: 1 }));
      return;
    }
    const bounds = boundsOf(renderNodes.map((node) => nodeRect(node)));
    setCamera((current) => fitToBounds(bounds, current.viewportWidth, current.viewportHeight, 84));
  }

  function switchMode(next: CanvasMode) {
    if (next === mode) return;
    setMode(next);
    setSelectedId(null);
    setHoverId(null);
    setTraceReport(null);
    setConnectFrom(null);
    setNudgePreview(null);
    setDragOverrides({});
    setRename(null);
    setError(null);
  }

  function focusNode(id: string) {
    const node = nodesById.get(id);
    if (!node) return;
    const rect = nodeRect(node);
    setCamera((current) => centerOn(current, { x: rect.x + rect.w / 2, y: rect.y + rect.h / 2 }));
    setSelectedId(id);
  }

  function localPoint(event: { clientX: number; clientY: number }): Point {
    const canvas = canvasRef.current;
    if (!canvas) return { x: 0, y: 0 };
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function hitNodeAt(world: Point): CanvasNode | null {
    for (let index = renderNodes.length - 1; index >= 0; index -= 1) {
      const node = renderNodes[index];
      if (mode !== "overlay" && !isNodeVisibleAtZoom(node, camera.zoom)) continue;
      if (pointInRect(world, nodeRect(node), 4 / camera.zoom)) return node;
    }
    return null;
  }

  function hitEdgeAt(world: Point): { routed: RoutedEdge; edge: CanvasEdge; index: number } | null {
    const tolerance = 10 / camera.zoom;
    for (const routed of displayRouted) {
      const edge = edgesById.get(routed.id);
      if (!edge) continue;
      const hit = hitTestPolyline(world, routed.points, tolerance);
      if (!hit) continue;
      if (hit.index <= 0 || hit.index >= routed.points.length - 2) continue;
      return { routed, edge, index: hit.index };
    }
    return null;
  }

  async function addSystemBox(world: Point) {
    const kind: GraphKind = mode === "live" ? "live" : "blueprint";
    if (kind === "blueprint" && planLocked) {
      setError("The blueprint is locked for this stage. Propose a Change Order to add systems.");
      return;
    }
    const existing = renderNodes.filter((node) => node.graph_kind === kind && !node.parent_id).length;
    const node = {
      node_type: "system",
      label: `System ${existing + 1}`,
      zoom_level: 0,
      lane: laneFromWorldX(world.x),
      x: Math.round(world.x),
      y: Math.round(world.y),
      w: 260,
      h: 116,
      mapped_state: "unmapped",
    };
    const created = await perform(() => hub.canvasNodeUpsert(projectId, kind, node));
    if (created) setTool("select");
  }

  async function connectNodes(source: CanvasNode, target: CanvasNode) {
    if (source.id === target.id) return;
    if (source.graph_kind !== target.graph_kind) {
      setError("Connect nodes inside the same graph. Use Overlay to compare blueprint and live.");
      return;
    }
    if (source.graph_kind === "blueprint" && planLocked) {
      setError("The blueprint is locked. Propose a Change Order to add edges.");
      return;
    }
    const ports = defaultPorts(source, target);
    const edge = {
      source_id: source.id,
      target_id: target.id,
      edge_type: "depends_on",
      label: "depends on",
      direction: "forward",
      source_port: ports.source_port,
      target_port: ports.target_port,
    };
    await perform(() => hub.canvasEdgeUpsert(projectId, source.graph_kind, edge));
  }

  async function runTrace(node: CanvasNode) {
    setError(null);
    setSelectedId(node.id);
    try {
      const report = await hub.canvasPathTrace(projectId, node.graph_kind, node.id, traceDirection);
      setTraceReport(report);
    } catch (caught) {
      setError(HubError.from(caught).message);
    }
  }

  async function renameNode(node: CanvasNode, value: string) {
    const label = value.trim();
    if (!label || label === node.label) return;
    await perform(() => hub.canvasNodeUpsert(projectId, node.graph_kind, { id: node.id, label }));
  }

  async function commitRename() {
    if (!rename) return;
    const node = nodesById.get(rename.id);
    const value = rename.value;
    setRename(null);
    if (node) await renameNode(node, value);
  }

  async function deleteNode(node: CanvasNode) {
    const ok = await perform(() => hub.canvasNodeDelete(projectId, node.graph_kind, node.id));
    if (ok) {
      setDragOverrides((current) => {
        if (!(node.id in current)) return current;
        const next = { ...current };
        delete next[node.id];
        return next;
      });
      setSelectedId(null);
      setRename(null);
    }
  }

  async function unpinNode(node: CanvasNode) {
    setDragOverrides((current) => {
      if (!(node.id in current)) return current;
      const next = { ...current };
      delete next[node.id];
      return next;
    });
    await perform(() => hub.canvasNodeUnpin(projectId, node.graph_kind, node.id));
  }

  function openChangeOrder(
    kind: "change" | "resolve",
    node: CanvasNode | null,
    label: string,
    violation: CanvasViolation | null,
  ) {
    setChangeOrderTarget({ node, violation });
    setChangeOrder({
      mode: kind,
      nodeLabel: node?.label ?? "blueprint",
      proposalLabel: label,
      rationale: "",
      orderId: null,
      error: null,
    });
  }

  async function submitChangeOrder() {
    if (!changeOrder) return;
    setChangeOrderBusy(true);
    setError(null);
    try {
      let proposal: Record<string, unknown> = {};
      if (changeOrder.mode === "change" && changeOrderTarget?.node) {
        proposal = {
          update_nodes: [
            { id: changeOrderTarget.node.id, label: changeOrder.proposalLabel.trim() },
          ],
        };
      }
      const result = await hub.canvasChangeOrderPropose(
        projectId,
        changeOrder.rationale.trim(),
        proposal,
      );
      const orderId =
        typeof result === "object" && result !== null && "id" in result
          ? String((result as { id?: unknown }).id ?? "")
          : "";
      if (!orderId) throw new Error("Change order id missing from Hub response");
      setChangeOrder({ ...changeOrder, orderId, error: null });
      refreshScenes();
    } catch (caught) {
      setChangeOrder({ ...changeOrder, error: HubError.from(caught).message });
    } finally {
      setChangeOrderBusy(false);
    }
  }

  async function applyChangeOrder(approved: boolean) {
    if (!changeOrder?.orderId) return;
    setChangeOrderBusy(true);
    setError(null);
    try {
      await hub.canvasChangeOrderApply(changeOrder.orderId, approved, approved ? "Approved in canvas" : "Rejected in canvas");
      setChangeOrder(null);
      setChangeOrderTarget(null);
      refreshScenes();
    } catch (caught) {
      setChangeOrder({ ...changeOrder, error: HubError.from(caught).message });
    } finally {
      setChangeOrderBusy(false);
    }
  }

  async function searchIcons(query: string) {
    setPickerBusy(true);
    setPickerError(null);
    try {
      const results = await hub.canvasIconSearch(query, undefined, true);
      setIconResults(results);
      const toFetch = results
        .slice(0, 24)
        .filter((item) => !item.svg_body && !fetchedIconsRef.current.has(`${item.library}:${item.name}`));
      if (toFetch.length > 0) {
        for (const item of toFetch) fetchedIconsRef.current.add(`${item.library}:${item.name}`);
        void Promise.all(
          toFetch.map(async (item) => {
            try {
              const full = await hub.canvasIconFetch(item.library, item.name);
              setIcons((current) => {
                const next = new Map(current);
                next.set(`${full.library}:${full.name}`, full);
                return next;
              });
            } catch {
              // Keep category fallback icon if SVG fetch fails.
            }
          }),
        );
      }
    } catch (caught) {
      setPickerError(HubError.from(caught).message);
    } finally {
      setPickerBusy(false);
    }
  }

  async function applyIcon(icon: IconDto) {
    if (!selectedNode) return;
    setPickerBusy(true);
    setPickerError(null);
    try {
      const full = icon.svg_body ? icon : await hub.canvasIconFetch(icon.library, icon.name);
      await hub.canvasNodeUpsert(projectId, selectedNode.graph_kind, {
        id: selectedNode.id,
        icon_library: full.library,
        icon_name: full.name,
        icon_palette: full.palette,
      });
      const key = `${full.library}:${full.name}`;
      fetchedIconsRef.current.add(key);
      setIcons((current) => {
        const next = new Map(current);
        next.set(key, full);
        return next;
      });
      setPickerOpen(false);
      refreshScenes();
    } catch (caught) {
      setPickerError(HubError.from(caught).message);
    } finally {
      setPickerBusy(false);
    }
  }

  async function uploadIcon(name: string, svg: string) {
    if (!selectedNode) return;
    setPickerBusy(true);
    setPickerError(null);
    try {
      const icon = await hub.canvasIconUpload(name, svg);
      await applyIcon(icon);
    } catch (caught) {
      setPickerError(HubError.from(caught).message);
      setPickerBusy(false);
    }
  }

  function onPointerDown(event: React.PointerEvent<HTMLCanvasElement>) {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const local = localPoint(event);
    const world = screenToWorld(camera, local);
    const lockedBlueprintGraph = mode === "blueprint" && planLocked;

    if (event.button === 1 || tool === "pan") {
      canvas.setPointerCapture?.(event.pointerId);
      dragRef.current = {
        type: "pan",
        lastX: event.clientX,
        lastY: event.clientY,
        moved: false,
        clearOnClick: false,
      };
      return;
    }
    if (tool === "box") {
      void addSystemBox(world);
      return;
    }
    if (tool === "connect") {
      const node = hitNodeAt(world);
      if (!node) {
        setConnectFrom(null);
        return;
      }
      if (node.graph_kind === "blueprint" && planLocked) {
        setError("The blueprint is locked. Propose a Change Order to connect blueprint nodes.");
        return;
      }
      if (!connectFrom) {
        setConnectFrom(node.id);
        setSelectedId(node.id);
        return;
      }
      const source = nodesById.get(connectFrom);
      setConnectFrom(null);
      if (source) void connectNodes(source, node);
      return;
    }
    if (tool === "trace") {
      const node = hitNodeAt(world);
      if (node) void runTrace(node);
      return;
    }

    // Select tool: node drag-to-pin, edge segment nudge, empty-space pan.
    const node = hitNodeAt(world);
    if (node) {
      setSelectedId(node.id);
      const rect = nodeRect(node);
      const locked = node.graph_kind === "blueprint" && (mode === "overlay" || lockedBlueprintGraph) && planLocked;
      try {
        canvas.setPointerCapture?.(event.pointerId);
      } catch {
        // Synthetic pointer events in tests may not bind an active pointer.
      }
      dragRef.current = {
        type: "node",
        id: node.id,
        kind: node.graph_kind,
        startClientX: event.clientX,
        startClientY: event.clientY,
        startNodeX: rect.x,
        startNodeY: rect.y,
        moved: false,
        locked,
      };
      return;
    }
    const edgeHit = hitEdgeAt(world);
    if (edgeHit) {
      const edge = edgeHit.edge;
      const locked = edge.graph_kind === "blueprint" && planLocked;
      if (!locked) {
        canvas.setPointerCapture?.(event.pointerId);
        const points = edgeHit.routed.points.map((point) => ({ ...point }));
        const a = points[edgeHit.index];
        const b = points[edgeHit.index + 1];
        dragRef.current = {
          type: "nudge",
          edgeId: edge.id,
          kind: edge.graph_kind,
          segmentIndex: edgeHit.index,
          startPoints: points,
          startWorld: world,
          horizontal: Math.abs(a.y - b.y) < 1e-6,
          moved: false,
        };
        return;
      }
    }
    canvas.setPointerCapture?.(event.pointerId);
    dragRef.current = {
      type: "pan",
      lastX: event.clientX,
      lastY: event.clientY,
      moved: false,
      clearOnClick: true,
    };
  }

  function onPointerMove(event: React.PointerEvent<HTMLCanvasElement>) {
    const drag = dragRef.current;
    if (!drag) {
      if (tool === "connect" && connectFrom) {
        setPointerWorld(screenToWorld(camera, localPoint(event)));
        return;
      }
      if (tool === "select" || tool === "trace") {
        const node = hitNodeAt(screenToWorld(camera, localPoint(event)));
        const nextHover = node?.id ?? null;
        if (nextHover !== hoverId) setHoverId(nextHover);
      } else if (hoverId !== null) {
        setHoverId(null);
      }
      return;
    }
    if (drag.type === "pan") {
      const dx = event.clientX - drag.lastX;
      const dy = event.clientY - drag.lastY;
      if (Math.abs(dx) + Math.abs(dy) > 1) drag.moved = true;
      drag.lastX = event.clientX;
      drag.lastY = event.clientY;
      setCamera((current) => panBy(current, dx, dy));
      return;
    }
    if (drag.type === "node") {
      if (drag.locked) {
        setError("Blueprint changes need an approved Change Order.");
        return;
      }
      const dxScreen = event.clientX - drag.startClientX;
      const dyScreen = event.clientY - drag.startClientY;
      if (!drag.moved && Math.hypot(dxScreen, dyScreen) < 2) return;
      drag.moved = true;
      const nextX = drag.startNodeX + dxScreen / camera.zoom;
      const nextY = drag.startNodeY + dyScreen / camera.zoom;
      setDragOverrides((current) => ({
        ...current,
        [drag.id]: { x: nextX, y: nextY, pending: false },
      }));
      return;
    }
    if (drag.type === "nudge") {
      drag.moved = true;
      const world = screenToWorld(camera, localPoint(event));
      const delta = drag.horizontal
        ? world.y - drag.startWorld.y
        : world.x - drag.startWorld.x;
      const points = nudgeSegment(drag.startPoints, drag.segmentIndex, delta);
      setNudgePreview({ edgeId: drag.edgeId, points });
    }
  }

  function onPointerUp(event: React.PointerEvent<HTMLCanvasElement>) {
    const canvas = canvasRef.current;
    try {
      if (canvas?.hasPointerCapture?.(event.pointerId)) canvas.releasePointerCapture?.(event.pointerId);
    } catch {
      // Pointer capture is unavailable in headless environments.
    }
    const drag = dragRef.current;
    dragRef.current = null;
    if (!drag) return;
    if (drag.type === "pan") {
      if (drag.clearOnClick && !drag.moved) setSelectedId(null);
      return;
    }
    if (drag.type === "node") {
      if (!drag.moved || drag.locked) return;
      const finalX = Math.round(drag.startNodeX + (event.clientX - drag.startClientX) / camera.zoom);
      const finalY = Math.round(drag.startNodeY + (event.clientY - drag.startClientY) / camera.zoom);
      setDragOverrides((current) => ({
        ...current,
        [drag.id]: { x: finalX, y: finalY, pending: true },
      }));
      void perform(async () => {
        try {
          await hub.canvasNodeMoveBatch(
            projectId,
            drag.kind,
            [{ id: drag.id, x: finalX, y: finalY, pinned: true }],
            true,
          );
        } catch (caught) {
          setDragOverrides((current) => {
            const next = { ...current };
            delete next[drag.id];
            return next;
          });
          throw caught;
        }
      });
      return;
    }
    if (drag.type === "nudge") {
      const preview = nudgePreview;
      setNudgePreview(null);
      if (!drag.moved || !preview) return;
      const waypoints = preview.points.slice(1, -1).map((point) => ({ x: point.x, y: point.y }));
      void perform(() =>
        hub.canvasEdgeSetWaypoints(
          projectId,
          drag.kind,
          drag.edgeId,
          waypoints.length > 0 ? waypoints : null,
        ),
      );
    }
  }

  function onDoubleClick(event: React.MouseEvent<HTMLCanvasElement>) {
    const local = localPoint(event);
    const world = screenToWorld(camera, local);
    const node = hitNodeAt(world);
    if (!node) return;
    const locked = node.graph_kind === "blueprint" && planLocked;
    if (locked) {
      setError("Blueprint labels are locked. Use a Change Order to rename this node.");
      return;
    }
    setSelectedId(node.id);
    setRename({ id: node.id, value: node.label });
  }

  const openViolationCount = violations.filter((violation) => violation.status === "open").length;
  const renameNodeForRect = rename ? nodesById.get(rename.id) ?? null : null;
  const renameScreen = renameNodeForRect
    ? worldToScreen(camera, nodeRect(renameNodeForRect))
    : null;
  const zoomToLevel = (targetZoom: number) => {
    setCamera((current) =>
      zoomAt(
        current,
        { x: current.viewportWidth / 2, y: current.viewportHeight / 2 },
        targetZoom / Math.max(current.zoom, 0.05),
      ),
    );
  };
  const openIconPickerFromRail = () => {
    if (!selectedNode) {
      setError("Select a node first to choose an architecture icon.");
      return;
    }
    if (!selectedEditable) {
      setError("Locked blueprint nodes require a Change Order before editing.");
      return;
    }
    setPickerError(null);
    setPickerOpen((open) => !open);
  };

  return (
    <section className="canvas-page" aria-label="System Canvas">
      <header className="canvas-topbar">
        <div className="canvas-topbar__left">
          <Tabs
            size="sm"
            items={MODES.map((item) => item.label)}
            value={Math.max(0, MODES.findIndex((item) => item.id === mode))}
            onChange={(index) => switchMode(MODES[index].id)}
            ariaLabel="Canvas mode"
          />
          {planLocked ? <Tag tone="neutral">Plan locked</Tag> : null}
          {openViolationCount > 0 ? (
            <StatusBadge status="blocked">
              {openViolationCount} Drift Block
            </StatusBadge>
          ) : null}
          {unmappedCount > 0 ? <Tag tone="sun">{unmappedCount} unmapped</Tag> : null}
        </div>
        <div className="canvas-topbar__right">
          <IconButton
            icon="arrows-maximize"
            label="Fit"
            size={22}
            iconSize={14}
            onClick={fitNow}
          />
          <IconButton
            icon="route-2"
            label="Toggle path trace tool"
            size={22}
            iconSize={14}
            className={tool === "trace" ? "is-active" : ""}
            aria-pressed={tool === "trace"}
            onClick={() => {
              setTool((current) => (current === "trace" ? "select" : "trace"));
              setConnectFrom(null);
              setError(null);
            }}
          />
          <IconButton
            icon={themeName === "light" ? "moon" : "sun"}
            label={themeName === "light" ? "Switch to dark blueprint theme" : "Switch to light theme"}
            size={22}
            iconSize={14}
            onClick={() => setThemeOverride(themeName === "light" ? "dark" : "light")}
          />
          <Button
            size="compact"
            tone="secondary"
            className={`canvas-pill-btn${aiOpen ? " is-active" : ""}`}
            aria-label="AI Co-Design"
            aria-pressed={aiOpen}
            onClick={() => setAiOpen((open) => !open)}
          >
            Co-Design
          </Button>
          <Button
            size="compact"
            tone="primary"
            className="canvas-pill-btn"
            onClick={() => {
              setTool("box");
              setConnectFrom(null);
              setError(null);
            }}
          >
            + Box
          </Button>
        </div>
      </header>

      {error || queryError ? (
        <div className="canvas-error-row">
          <Alert
            tone="danger"
            title={queryError ? "Hub data unavailable" : "Canvas action blocked"}
            text={(error ?? queryError?.message) ?? "Unknown canvas error"}
          />
          <IconButton icon="x" label="Dismiss canvas error" size={22} iconSize={13} onClick={() => setError(null)} />
        </div>
      ) : null}

      <div className="canvas-body">
        <div className="canvas-stage" ref={hostRef} data-canvas-theme={themeName}>
          <canvas
            ref={canvasRef}
            className={`canvas-gl canvas-gl--${tool}`}
            aria-label="System graph WebGL2 canvas"
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerLeave={() => {
              setPointerWorld(null);
              setHoverId(null);
            }}
            onDoubleClick={onDoubleClick}
          />

          {!webglAvailable ? (
            <div className="canvas-fallback" role="alert">
              <Alert
                tone="warning"
                title="WebGL2 is required"
                text="The System Canvas renders 100% in a WebGL2 viewport. Enable hardware acceleration or use a WebGL2-capable browser."
              />
            </div>
          ) : null}

          <div className="canvas-toolstrip" role="toolbar" aria-label="Canvas tools">
            {TOOLS.map((item) => (
              <button
                key={item.id}
                type="button"
                className={`canvas-toolstrip__btn${tool === item.id ? " is-active" : ""}`}
                aria-label={item.label}
                aria-pressed={tool === item.id}
                title={item.label}
                onClick={() => {
                  setTool(item.id);
                  setConnectFrom(null);
                  setError(null);
                }}
              >
                <TablerIcon name={item.icon} size={14} />
              </button>
            ))}
            <button
              type="button"
              className={`canvas-toolstrip__btn${pickerOpen ? " is-active" : ""}`}
              aria-label="Icon Picker"
              aria-pressed={pickerOpen}
              title="Icon Picker"
              onClick={openIconPickerFromRail}
            >
              <TablerIcon name="sparkles" size={14} />
            </button>
          </div>

          <div className="canvas-hud-bottom">
            <div className="canvas-hud-pill canvas-lod-pill" role="group" aria-label="Zoom levels">
              {LOD_LEVELS.map((item) => {
                const active = zoom === item.level;
                return (
                  <button
                    key={item.level}
                    type="button"
                    className={`canvas-lod-pill__btn${active ? " is-active" : ""}`}
                    aria-pressed={active}
                    onClick={() => zoomToLevel(item.zoom)}
                  >
                    {active ? zoomLevelLabel(item.level) : item.short}
                  </button>
                );
              })}
              <span className="canvas-hud-sep" aria-hidden="true" />
              <IconButton
                icon="minus"
                label="Zoom out"
                size={22}
                iconSize={12}
                radius="pill"
                onClick={() =>
                  setCamera((current) =>
                    zoomAt(current, { x: current.viewportWidth / 2, y: current.viewportHeight / 2 }, 1 / 1.2),
                  )
                }
              />
              <span className="canvas-zoomlabel" aria-label="Zoom level">{Math.round(camera.zoom * 100)}%</span>
              <IconButton
                icon="plus"
                label="Zoom in"
                size={22}
                iconSize={12}
                radius="pill"
                onClick={() =>
                  setCamera((current) =>
                    zoomAt(current, { x: current.viewportWidth / 2, y: current.viewportHeight / 2 }, 1.2),
                  )
                }
              />
            </div>

            <div className="canvas-hud-pill canvas-legend" aria-label="Status legend">
              <span className="canvas-legend__item">
                <span className="canvas-legend__dot canvas-legend__dot--approved" aria-hidden="true" />
                Approved
              </span>
              <span className="canvas-legend__item">
                <span className="canvas-legend__dot canvas-legend__dot--review" aria-hidden="true" />
                In review
              </span>
              <span className="canvas-legend__item">
                <span className="canvas-legend__dot canvas-legend__dot--claimed" aria-hidden="true" />
                Claimed
              </span>
              <span className="canvas-legend__item">
                <span className="canvas-legend__dot canvas-legend__dot--drift" aria-hidden="true" />
                Drift block
              </span>
              <span className="canvas-legend__item">
                <span className="canvas-legend__dot canvas-legend__dot--planned" aria-hidden="true" />
                Planned
              </span>
            </div>
          </div>

          {rename && renameScreen && renameNodeForRect ? (
            <input
              ref={renameInputRef}
              className="canvas-rename"
              aria-label="Rename node"
              style={{
                left: Math.max(8, renameScreen.x),
                top: Math.max(8, renameScreen.y),
                width: Math.max(160, nodeRect(renameNodeForRect).w * camera.zoom),
              }}
              value={rename.value}
              onChange={(event) => setRename({ ...rename, value: event.target.value })}
              onBlur={() => void commitRename()}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  void commitRename();
                } else if (event.key === "Escape") {
                  event.preventDefault();
                  setRename(null);
                }
              }}
            />
          ) : null}

          <IconPickerPanel
            open={pickerOpen && selectedEditable}
            busy={pickerBusy}
            results={iconResults}
            loadedIcons={icons}
            themeName={themeName}
            error={pickerError}
            onSearch={(query) => void searchIcons(query)}
            onPick={(icon) => void applyIcon(icon)}
            onUpload={(name, svg) => void uploadIcon(name, svg)}
            onClose={() => setPickerOpen(false)}
          />

          <AIDesignDrawer
            open={aiOpen}
            projectId={projectId}
            onClose={() => setAiOpen(false)}
          />
        </div>

        <CanvasInspector
          node={selectedNode}
          planLocked={planLocked}
          violations={violations}
          nodeCount={renderNodes.filter((node) => node.graph_kind === (mode === "live" ? "live" : "blueprint")).length}
          edgeCount={renderEdges.length}
          unmappedCount={unmappedCount}
          busy={busy}
          traceReport={traceReport}
          traceDirection={traceDirection}
          nodesById={nodesById}
          onTraceDirectionChange={setTraceDirection}
          onClearTrace={() => setTraceReport(null)}
          onSaveLabel={(node, label) => renameNode(node, label)}
          onDelete={(node) => void deleteNode(node)}
          onUnpin={(node) => void unpinNode(node)}
          onOpenIcons={() => {
            setPickerError(null);
            setPickerOpen(true);
          }}
          onProposeChangeOrder={(kind, node, label, violation) =>
            openChangeOrder(kind, node, label, violation)
          }
          onFocusNode={focusNode}
          onSelectNode={setSelectedId}
        />
      </div>

      <ChangeOrderDialog
        state={changeOrder}
        busy={changeOrderBusy}
        onChange={setChangeOrder}
        onCancel={() => {
          setChangeOrder(null);
          setChangeOrderTarget(null);
        }}
        onPropose={() => void submitChangeOrder()}
        onApply={(approved) => void applyChangeOrder(approved)}
      />
    </section>
  );
}
