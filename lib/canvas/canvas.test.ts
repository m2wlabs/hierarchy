import { describe, expect, it, vi } from "vitest";
import {
  boundsOf,
  centerOn,
  clampZoom,
  createCamera,
  fitToBounds,
  panBy,
  screenToWorld,
  worldToScreen,
  zoomAt,
} from "./camera";
import { autoLayout, defaultPorts, packChildren, LANE_GAP, LANE_TOP, LANE_WIDTH } from "./laneLayout";
import {
  isEdgeVisibleAtZoom,
  isNodeVisibleAtZoom,
  overlayVisibility,
  visibleNodeZoomLevels,
  zoomLevelFor,
  zoomLevelLabel,
} from "./lod";
import {
  buildWireGeometry,
  distributePorts,
  isStrictlyOrthogonal,
  nudgeSegment,
  parseWaypoints,
  routeEdge,
  routeEdges,
  routeOrthogonal,
  simplifyOrthogonal,
} from "./orthogonalRouter";
import { edgeIdsWithDrift, nodesWithDrift, traceHighlights, traceScene } from "./pathTracer";
import { SpatialIndex, distanceToPolyline, hitTestPolyline, pointInRect, pointSegmentDistance } from "./spatial";
import {
  estimateTextureBytes,
  MAX_ICON_CACHE_BYTES,
  MAX_TEXT_CACHE_BYTES,
  pickIconBucket,
  resolveSvgMarkup,
  TextureLru,
  type IconCachedCanvas,
} from "./textTexture";
import { DARK_BLUEPRINT_THEME, LIGHT_THEME, nodeRect, statusColor, type CanvasEdge, type CanvasNode, type PortSide } from "./types";
import { hexToRgba } from "./webgl/glUtils";
import { CanvasRenderer } from "./webgl/renderer";
import type { IconDto } from "@/lib/hub/bindings/IconDto";

function node(id: string, overrides: Partial<CanvasNode> = {}): CanvasNode {
  return {
    id,
    graph_kind: "blueprint",
    node_type: "system",
    label: id,
    parent_id: null,
    path: null,
    plan_task_id: null,
    x: 0,
    y: 0,
    w: 260,
    h: 116,
    status: null,
    zoom_level: 0,
    lane: "service",
    icon_library: null,
    icon_name: null,
    icon_palette: false,
    pinned: false,
    mapped_state: "mapped",
    blueprint_node_id: null,
    path_globs_json: "[]",
    contract_kind: null,
    agent_id: null,
    phase_id: null,
    ...overrides,
  };
}

function edge(id: string, source: string, target: string, overrides: Partial<CanvasEdge> = {}): CanvasEdge {
  return {
    id,
    graph_kind: "blueprint",
    source_id: source,
    target_id: target,
    edge_type: "depends_on",
    label: null,
    direction: "forward",
    source_port: "E",
    target_port: "W",
    waypoints_json: null,
    drift_status: "ok",
    evidence_paths_json: "[]",
    ...overrides,
  };
}

function segmentHitsRect(
  a: { x: number; y: number },
  b: { x: number; y: number },
  rect: { x: number; y: number; w: number; h: number },
): boolean {
  // Strictly horizontal or vertical segments only.
  const eps = 0.01;
  if (Math.abs(a.y - b.y) < eps) {
    if (a.y <= rect.y - eps || a.y >= rect.y + rect.h + eps) return false;
    const minX = Math.min(a.x, b.x);
    const maxX = Math.max(a.x, b.x);
    return maxX > rect.x + eps && minX < rect.x + rect.w - eps;
  }
  if (a.x <= rect.x - eps || a.x >= rect.x + rect.w + eps) return false;
  const minY = Math.min(a.y, b.y);
  const maxY = Math.max(a.y, b.y);
  return maxY > rect.y + eps && minY < rect.y + rect.h - eps;
}

describe("camera", () => {
  it("preserves the world point under the cursor when zooming", () => {
    const camera = createCamera(1280, 720);
    const cursor = { x: 412, y: 287 };
    const before = screenToWorld(camera, cursor);
    const zoomed = zoomAt(camera, cursor, 1.8);
    const after = screenToWorld(zoomed, cursor);
    expect(after.x).toBeCloseTo(before.x, 6);
    expect(after.y).toBeCloseTo(before.y, 6);
    expect(zoomed.zoom).toBeCloseTo(1.8, 6);
  });

  it("clamps zoom and pans in world units", () => {
    expect(clampZoom(0.0001)).toBe(0.05);
    expect(clampZoom(99)).toBe(8);
    const camera = createCamera(1000, 600);
    const panned = panBy(camera, 100, -50);
    expect(panned.x).toBeCloseTo(-100, 6);
    expect(panned.y).toBeCloseTo(50, 6);
    const screen = worldToScreen(panned, { x: 0, y: 0 });
    expect(screen.x).toBeCloseTo(100, 6);
    expect(screen.y).toBeCloseTo(-50, 6);
  });

  it("fits bounds inside the viewport and centers on a point", () => {
    const bounds = boundsOf([
      { x: 0, y: 0, w: 200, h: 100 },
      { x: 400, y: 300, w: 200, h: 100 },
    ]);
    expect(bounds).toEqual({ x: 0, y: 0, w: 600, h: 400 });
    const fitted = fitToBounds(bounds, 1200, 800, 80);
    expect(fitted.zoom).toBeGreaterThan(0.5);
    expect(fitted.zoom).toBeLessThanOrEqual(1.4);
    const centered = centerOn(fitted, { x: 300, y: 200 }, 1);
    expect(centered.x + centered.viewportWidth / 2).toBeCloseTo(300, 6);
    expect(centered.y + centered.viewportHeight / 2).toBeCloseTo(200, 6);
    expect(boundsOf([])).toBeNull();
    expect(fitToBounds(null, 800, 600)).toMatchObject({ zoom: 1 });
  });
});

describe("semantic zoom (LOD)", () => {
  it("maps camera zoom to the four semantic levels", () => {
    expect(zoomLevelFor(0.2)).toBe(0);
    expect(zoomLevelFor(0.35)).toBe(1);
    expect(zoomLevelFor(0.74)).toBe(1);
    expect(zoomLevelFor(0.75)).toBe(2);
    expect(zoomLevelFor(1.35)).toBe(2);
    expect(zoomLevelFor(1.36)).toBe(3);
    expect(zoomLevelLabel(0)).toContain("Systems");
    expect(zoomLevelLabel(3)).toContain("Contracts");
    expect(visibleNodeZoomLevels(0.2)).toEqual([0]);
    expect(visibleNodeZoomLevels(0.5)).toEqual([0, 1]);
    expect(visibleNodeZoomLevels(1)).toEqual([0, 1, 2]);
    expect(visibleNodeZoomLevels(2)).toEqual([0, 1, 2, 3]);
  });

  it("filters nodes and edges by zoom level", () => {
    const fileNode = node("file", { zoom_level: 2 });
    expect(isNodeVisibleAtZoom(fileNode, 0.5)).toBe(false);
    expect(isNodeVisibleAtZoom(fileNode, 1)).toBe(true);
    expect(isEdgeVisibleAtZoom({ zoom: 0.5, sourceZoom: 0, targetZoom: 0, highlighted: false, drift: false })).toBe(true);
    expect(isEdgeVisibleAtZoom({ zoom: 1, sourceZoom: 2, targetZoom: 2, highlighted: false, drift: false })).toBe(false);
    expect(isEdgeVisibleAtZoom({ zoom: 1, sourceZoom: 2, targetZoom: 2, highlighted: true, drift: false })).toBe(true);
    expect(isEdgeVisibleAtZoom({ zoom: 2, sourceZoom: 2, targetZoom: 2, highlighted: false, drift: true })).toBe(true);
    expect(isEdgeVisibleAtZoom({ zoom: 2, sourceZoom: 0, targetZoom: 0, highlighted: false, drift: false })).toBe(false);
  });

  it("ghosts unbuilt blueprint shells and unmapped live nodes in overlay", () => {
    expect(overlayVisibility({ kind: "blueprint", mode: "overlay", mappedState: "mapped" })).toBe("ghost");
    expect(overlayVisibility({ kind: "live", mode: "overlay", mappedState: "unmapped" })).toBe("ghost");
    expect(overlayVisibility({ kind: "live", mode: "overlay", mappedState: "mapped" })).toBe("solid");
    expect(overlayVisibility({ kind: "live", mode: "blueprint", mappedState: "mapped" })).toBe("hidden");
    expect(overlayVisibility({ kind: "blueprint", mode: "live", mappedState: "mapped" })).toBe("hidden");
  });
});

describe("lane layout", () => {
  it("keeps pinned nodes fixed and lays out others deterministically in lanes", () => {
    const pinned = node("pinned", { x: 123, y: 456, lane: "api", pinned: true });
    const a = node("a", { lane: "client", x: null, y: null });
    const b = node("b", { lane: "service", x: null, y: null });
    const first = autoLayout([b, pinned, a], true);
    const second = autoLayout([a, b, pinned], true);
    const p = first.find((item) => item.id === "pinned")!;
    expect(p.x).toBe(123);
    expect(p.y).toBe(456);
    const aNode = first.find((item) => item.id === "a")!;
    const bNode = first.find((item) => item.id === "b")!;
    expect(aNode.x).toBe(0);
    expect(bNode.x).toBe(3 * (LANE_WIDTH + LANE_GAP));
    expect(aNode.y).toBe(LANE_TOP);
    expect(bNode.y).toBe(LANE_TOP);
    expect(second.map((item) => [item.id, item.x, item.y])).toEqual(
      first.map((item) => [item.id, item.x, item.y]),
    );
  });

  it("moves unpinned nodes when respectPins is false and packs children", () => {
    const pinned = node("pinned", { x: 999, y: 999, lane: "client", pinned: true });
    const unpinned = autoLayout([pinned], false)[0];
    expect(unpinned.x).not.toBe(999);
    const packed = packChildren(
      { x: 0, y: 0, w: 400, h: 300 },
      [node("child", { w: 150, h: 80 }), node("child2", { w: 150, h: 80 })],
    );
    expect(packed.get("child")).toMatchObject({ x: 20, y: 46, w: 150, h: 80 });
    expect(packed.get("child2")?.x).toBe(186);
  });

  it("picks default source and target ports by lane direction", () => {
    const left = node("left", { lane: "api", x: 0, y: 0 });
    const right = node("right", { lane: "data", x: 900, y: 0 });
    expect(defaultPorts(left, right)).toEqual({ source_port: "E", target_port: "W" });
    expect(defaultPorts(right, left)).toEqual({ source_port: "S", target_port: "S" });
  });
});

describe("orthogonal router", () => {
  it("routes every wire with strictly horizontal or vertical segments", () => {
    const points = routeOrthogonal({ x: 0, y: 0 }, "E", { x: 420, y: 240 }, "W", []);
    expect(points.length).toBeGreaterThanOrEqual(2);
    expect(isStrictlyOrthogonal(points)).toBe(true);
    for (let i = 0; i < points.length - 1; i += 1) {
      const a = points[i];
      const b = points[i + 1];
      expect(Math.abs(a.x - b.x) < 1e-6 || Math.abs(a.y - b.y) < 1e-6).toBe(true);
    }
  });

  it("routes around obstacles without crossing them", () => {
    const source = node("source", { x: 0, y: 120, w: 200, h: 100, lane: "api" });
    const target = node("target", { x: 760, y: 120, w: 200, h: 100, lane: "data" });
    const blocker = node("blocker", { x: 300, y: 20, w: 300, h: 300, lane: "service" });
    const wired = routeEdge(
      edge("e1", "source", "target"),
      {
        edgeId: "e1",
        sourcePort: "E",
        targetPort: "W",
        source: { x: 200, y: 170 },
        target: { x: 760, y: 170 },
      },
      [source, target, blocker],
      [],
    );
    expect(isStrictlyOrthogonal(wired.points)).toBe(true);
    const blockerRect = nodeRect(blocker);
    for (let i = 0; i < wired.points.length - 1; i += 1) {
      expect(segmentHitsRect(wired.points[i], wired.points[i + 1], blockerRect)).toBe(false);
    }
    // Must bend around the blocker instead of cutting straight through.
    expect(wired.points.length).toBeGreaterThan(2);
  });

  it("honors manual waypoints and keeps them orthogonal", () => {
    const raw = JSON.stringify([{ x: 300, y: 60 }]);
    expect(parseWaypoints(raw)).toHaveLength(1);
    expect(parseWaypoints("not json")).toEqual([]);
    const source = node("source", { x: 0, y: 160, w: 200, h: 100 });
    const target = node("target", { x: 700, y: 160, w: 200, h: 100 });
    const wired = routeEdge(
      edge("e2", "source", "target", { waypoints_json: raw }),
      {
        edgeId: "e2",
        sourcePort: "E",
        targetPort: "W",
        source: { x: 200, y: 210 },
        target: { x: 700, y: 210 },
      },
      [source, target],
    );
    expect(isStrictlyOrthogonal(wired.points)).toBe(true);
    expect(wired.points.some((point) => point.x === 300)).toBe(true);
    expect(wired.points.some((point) => point.y === 60)).toBe(true);
  });

  it("distributes ports across shared sides and routeEdges returns one route per edge", () => {
    const nodes = [
      node("a", { x: 0, y: 0, w: 200, h: 100, lane: "client" }),
      node("b", { x: 700, y: 0, w: 200, h: 100, lane: "api" }),
      node("c", { x: 700, y: 300, w: 200, h: 100, lane: "api" }),
    ];
    const edges = [
      edge("e1", "a", "b", { source_port: "E", target_port: "W" }),
      edge("e2", "a", "c", { source_port: "E", target_port: "W" }),
    ];
    const assignments = distributePorts(nodes, edges);
    const e1 = assignments.get("e1")!;
    const e2 = assignments.get("e2")!;
    expect(e1.source.y).not.toBe(e2.source.y);
    const routed = routeEdges(nodes, edges);
    expect(routed).toHaveLength(2);
    for (const item of routed) expect(isStrictlyOrthogonal(item.points)).toBe(true);
  });

  it("decomposes wires into straight segments, quarter arcs and an arrow", () => {
    const primitives = buildWireGeometry([
      { x: 0, y: 0 },
      { x: 120, y: 0 },
      { x: 120, y: 120 },
    ]);
    expect(primitives.some((primitive) => primitive.kind === 0)).toBe(true);
    const arcs = primitives.filter((primitive) => primitive.kind === 1);
    expect(arcs).toHaveLength(1);
    expect(primitives.some((primitive) => primitive.kind === 2)).toBe(true);
    expect(() =>
      buildWireGeometry([
        { x: 0, y: 0 },
        { x: 50, y: 40 },
      ]),
    ).toThrow(/orthogonal/);
  });

  it("clamps bend radius on short segments so corners never fold", () => {
    const primitives = buildWireGeometry(
      [
        { x: 0, y: 0 },
        { x: 6, y: 0 },
        { x: 6, y: 6 },
      ],
      { radius: 40 },
    );
    const arc = primitives.find((primitive) => primitive.kind === 1);
    expect(arc).toBeDefined();
    if (arc && arc.kind === 1) {
      expect(arc.r).toBeLessThanOrEqual(6 * 0.45 + 1e-6);
    }
    expect(() =>
      buildWireGeometry([
        { x: 0, y: 0 },
        { x: 4, y: 0 },
        { x: 4, y: 4 },
      ]),
    ).not.toThrow();
  });

  it("nudges interior segments and refuses to move endpoint segments", () => {
    const points = simplifyOrthogonal([
      { x: 0, y: 0 },
      { x: 100, y: 0 },
      { x: 100, y: 100 },
      { x: 300, y: 100 },
      { x: 300, y: 200 },
    ]);
    const nudged = nudgeSegment(points, 2, 25);
    expect(nudged[0]).toEqual({ x: 0, y: 0 });
    expect(nudged[nudged.length - 1]).toEqual({ x: 300, y: 200 });
    expect(nudged[2].y).toBe(125);
    expect(nudged[3].y).toBe(125);
    expect(nudgeSegment(points, 0, 25)).toEqual(points);
    const vertical = nudgeSegment(points, 1, 15);
    expect(vertical[1].x).toBe(115);
    expect(vertical[2].x).toBe(115);
    expect(isStrictlyOrthogonal(nudged)).toBe(true);
    expect(isStrictlyOrthogonal(vertical)).toBe(true);
  });
});

describe("spatial index and hit testing", () => {
  it("hits, queries and measures distances", () => {
    const index = new SpatialIndex(200);
    index.rebuild([
      { id: "a", rect: { x: 0, y: 0, w: 100, h: 80 } },
      { id: "b", rect: { x: 400, y: 300, w: 100, h: 80 } },
      { id: "c", rect: { x: 30, y: 30, w: 40, h: 40 } },
    ]);
    expect(index.hitTest({ x: 45, y: 45 })?.id).toBe("c");
    expect(index.hitTest({ x: 350, y: 100 })).toBeNull();
    expect(index.query({ x: 20, y: 20, w: 80, h: 80 }).map((item) => item.id).sort()).toEqual(["a", "c"]);
    expect(pointInRect({ x: 0, y: 0 }, { x: 0, y: 0, w: 10, h: 10 })).toBe(true);
    expect(pointSegmentDistance({ x: 5, y: 5 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBeCloseTo(5, 6);
    const line = [{ x: 0, y: 0 }, { x: 100, y: 0 }, { x: 100, y: 100 }];
    expect(distanceToPolyline({ x: 50, y: 10 }, line)).toBeCloseTo(10, 6);
    expect(hitTestPolyline({ x: 95, y: 50 }, line, 10)?.index).toBe(1);
    expect(hitTestPolyline({ x: 400, y: 400 }, line, 10)).toBeNull();
  });
});

describe("path tracer", () => {
  const nodes = [node("a"), node("b"), node("c"), node("d")];
  const edges = [edge("e1", "a", "b"), edge("e2", "b", "c"), edge("e3", "a", "d")];

  it("walks downstream, upstream and both directions", () => {
    const down = traceScene(nodes, edges, "a", "downstream");
    expect([...down.visited].sort()).toEqual(["a", "b", "c", "d"]);
    expect(down.hop.get("c")).toBe(2);
    expect([...down.edges].sort()).toEqual(["e1", "e2", "e3"]);
    const up = traceScene(nodes, edges, "c", "upstream");
    expect([...up.visited].sort()).toEqual(["a", "b", "c"]);
    expect(up.upstream.has("b")).toBe(true);
    const both = traceScene(nodes, edges, "b", "both");
    expect([...both.visited].sort()).toEqual(["a", "b", "c", "d"]);
  });

  it("highlights hover fallback and drift sets", () => {
    const hover = traceHighlights({ nodes, edges, startId: null, hoverId: "a", direction: "downstream" });
    expect(hover.visited.has("c")).toBe(true);
    const empty = traceHighlights({ nodes, edges, startId: null, hoverId: null, direction: "downstream" });
    expect(empty.visited.size).toBe(0);
    const violations = [
      { id: "v1", task_id: null, kind: "forbidden_edge", source_node_id: "a", target_node_id: "c", live_edge_id: "le1", message: "no", status: "open", created_at: 1 },
      { id: "v2", task_id: null, kind: "forbidden_edge", source_node_id: "b", target_node_id: "d", live_edge_id: "le2", message: "resolved", status: "resolved", created_at: 1 },
    ];
    expect([...nodesWithDrift(violations)].sort()).toEqual(["a", "c"]);
    expect([...edgeIdsWithDrift(violations)]).toEqual(["le1"]);
  });
});

describe("texture cache and palette helpers", () => {
  type Entry = { bytes: number; id: string };
  it("evicts least-recently-used textures under a byte budget", () => {
    const lru = new TextureLru<Entry>(100);
    lru.set("a", { bytes: 40, id: "a" });
    lru.set("b", { bytes: 40, id: "b" });
    expect(lru.get("a")?.id).toBe("a");
    lru.set("c", { bytes: 40, id: "c" });
    expect(lru.has("b")).toBe(false);
    expect(lru.has("a")).toBe(true);
    expect(lru.has("c")).toBe(true);
    expect(lru.bytes).toBe(80);
    lru.set("huge", { bytes: 500, id: "huge" });
    expect(lru.size).toBe(0);
    expect(lru.bytes).toBe(0);
    expect(MAX_TEXT_CACHE_BYTES).toBeGreaterThan(0);
    expect(MAX_ICON_CACHE_BYTES).toBeGreaterThan(MAX_TEXT_CACHE_BYTES);
  });

  it("picks icon texture buckets and estimates mipmapped bytes", () => {
    expect(pickIconBucket(24)).toBe(256);
    expect(pickIconBucket(256)).toBe(256);
    expect(pickIconBucket(400)).toBe(512);
    expect(pickIconBucket(900)).toBe(1024);
    expect(estimateTextureBytes(256, 256)).toBeGreaterThan(256 * 256 * 4);
    const icon: IconDto = {
      library: "custom",
      name: "box",
      palette: false,
      category: null,
      svg_body: '<path d="M0 0h24v24H0z"/>',
      view_box: "0 0 24 24",
      source: "custom",
    };
    const markup = resolveSvgMarkup(icon);
    expect(markup).toContain("<svg");
    expect(markup).toContain("viewBox=\"0 0 24 24\"");
    expect(resolveSvgMarkup({ ...icon, svg_body: "<svg>ok</svg>" })).toBe("<svg>ok</svg>");
  });

  it("resolves theme tokens and status colors", () => {
    expect(statusColor("approved", LIGHT_THEME)).toEqual(LIGHT_THEME.approved);
    expect(statusColor("blocked", DARK_BLUEPRINT_THEME)).toEqual(DARK_BLUEPRINT_THEME.danger);
    expect(statusColor(null, LIGHT_THEME)).toEqual(LIGHT_THEME.boxStroke);
    expect(LIGHT_THEME.name).toBe("light");
    expect(DARK_BLUEPRINT_THEME.name).toBe("dark");
    expect(hexToRgba("#ff8000")).toEqual([1, 128 / 255, 0, 1]);
  });
});

describe("WebGL renderer fallback", () => {
  it("reports unavailable instead of throwing when WebGL2 is missing", () => {
    const canvas = {
      getContext: vi.fn(() => null),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      width: 0,
      height: 0,
    } as unknown as HTMLCanvasElement;
    const renderer = new CanvasRenderer(canvas);
    expect(renderer.available).toBe(false);
    expect(() =>
      renderer.render({
        mode: "blueprint",
        camera: createCamera(800, 600),
        nodes: [node("a")],
        edges: [],
        routed: [],
        violations: [],
        selectedId: null,
        hoverId: null,
        trace: null,
      }),
    ).not.toThrow();
    renderer.dispose();
    expect(canvas.removeEventListener).toHaveBeenCalledWith("webglcontextlost", expect.any(Function));
  });
});

void (null as unknown as IconCachedCanvas);
void (null as unknown as PortSide);
