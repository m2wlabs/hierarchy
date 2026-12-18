import { defaultPorts } from "./laneLayout";
import { inflateRect, rectsIntersect } from "./spatial";
import type { CanvasEdge, CanvasNode, Point, PortSide, Rect } from "./types";
import { nodeRect } from "./types";

export const PORT_STUB = 16;
export const OBSTACLE_MARGIN = 14;
export const BEND_PENALTY = 40;
export const CROSSING_PENALTY = 120;
export const BEND_RADIUS = 10;

export type PortAssignment = {
  edgeId: string;
  sourcePort: PortSide;
  targetPort: PortSide;
  source: Point;
  target: Point;
};

export type RoutedEdge = {
  id: string;
  points: Point[];
  sourcePort: PortSide;
  targetPort: PortSide;
  source: Point;
  target: Point;
};

export type AxisAligned = { horizontal: true; y: number; x1: number; x2: number } | {
  horizontal: false;
  x: number;
  y1: number;
  y2: number;
};

export function portPoint(rect: Rect, side: PortSide, ratio = 0.5): Point {
  const t = Math.max(0.08, Math.min(0.92, ratio));
  switch (side) {
    case "N":
      return { x: rect.x + rect.w * t, y: rect.y };
    case "S":
      return { x: rect.x + rect.w * t, y: rect.y + rect.h };
    case "E":
      return { x: rect.x + rect.w, y: rect.y + rect.h * t };
    case "W":
      return { x: rect.x, y: rect.y + rect.h * t };
  }
}

export function stubPoint(point: Point, side: PortSide, distance = PORT_STUB): Point {
  switch (side) {
    case "N":
      return { x: point.x, y: point.y - distance };
    case "S":
      return { x: point.x, y: point.y + distance };
    case "E":
      return { x: point.x + distance, y: point.y };
    case "W":
      return { x: point.x - distance, y: point.y };
  }
}

/**
 * Distribute attachment points across the middle 70% of each side so parallel
 * wires never overlap. Edges are sorted by the opposite endpoint coordinate.
 */
export function distributePorts(
  nodes: CanvasNode[],
  edges: CanvasEdge[],
): Map<string, PortAssignment> {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const rectById = new Map(nodes.map((node) => [node.id, nodeRect(node)]));
  const groups = new Map<string, Array<{ edgeId: string; end: "source" | "target"; side: PortSide; otherCoord: number }>>();
  for (const edge of edges) {
    const source = byId.get(edge.source_id);
    const target = byId.get(edge.target_id);
    if (!source || !target) continue;
    const fallback = defaultPorts(source, target);
    const sourceSide = (edge.source_port || fallback.source_port) as PortSide;
    const targetSide = (edge.target_port || fallback.target_port) as PortSide;
    const sourceRect = rectById.get(source.id)!;
    const targetRect = rectById.get(target.id)!;
    const sourceKey = `${source.id}:${sourceSide}`;
    const targetKey = `${target.id}:${targetSide}`;
    const sourceGroup = groups.get(sourceKey) ?? [];
    sourceGroup.push({
      edgeId: edge.id,
      end: "source",
      side: sourceSide,
      otherCoord: targetRect.y + targetRect.h / 2,
    });
    groups.set(sourceKey, sourceGroup);
    const targetGroup = groups.get(targetKey) ?? [];
    targetGroup.push({
      edgeId: edge.id,
      end: "target",
      side: targetSide,
      otherCoord: sourceRect.y + sourceRect.h / 2,
    });
    groups.set(targetKey, targetGroup);
  }
  const ratioByEdgeEnd = new Map<string, number>();
  for (const [, group] of groups) {
    const horizontalSide = group[0].side === "E" || group[0].side === "W";
    group.sort((a, b) =>
      horizontalSide
        ? a.otherCoord - b.otherCoord || a.edgeId.localeCompare(b.edgeId)
        : a.otherCoord - b.otherCoord || a.edgeId.localeCompare(b.edgeId),
    );
    group.forEach((item, index) => {
      const ratio = 0.15 + ((index + 1) / (group.length + 1)) * 0.7;
      ratioByEdgeEnd.set(`${item.edgeId}:${item.end}`, ratio);
    });
  }
  const out = new Map<string, PortAssignment>();
  for (const edge of edges) {
    const source = byId.get(edge.source_id);
    const target = byId.get(edge.target_id);
    if (!source || !target) continue;
    const fallback = defaultPorts(source, target);
    const sourcePort = (edge.source_port || fallback.source_port) as PortSide;
    const targetPort = (edge.target_port || fallback.target_port) as PortSide;
    const sourceRect = rectById.get(source.id)!;
    const targetRect = rectById.get(target.id)!;
    const sourcePoint = portPoint(
      sourceRect,
      sourcePort,
      ratioByEdgeEnd.get(`${edge.id}:source`) ?? 0.5,
    );
    const targetPoint = portPoint(
      targetRect,
      targetPort,
      ratioByEdgeEnd.get(`${edge.id}:target`) ?? 0.5,
    );
    out.set(edge.id, {
      edgeId: edge.id,
      sourcePort,
      targetPort,
      source: sourcePoint,
      target: targetPoint,
    });
  }
  return out;
}

export function parseWaypoints(raw: string | null | undefined): Point[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (item): item is Point =>
          typeof item === "object" &&
          item !== null &&
          Number.isFinite((item as Point).x) &&
          Number.isFinite((item as Point).y),
      )
      .map((item) => ({ x: item.x, y: item.y }));
  } catch {
    return [];
  }
}

/** Collapse duplicate and collinear consecutive points. */
export function simplifyOrthogonal(points: Point[]): Point[] {
  const deduped: Point[] = [];
  for (const point of points) {
    const last = deduped[deduped.length - 1];
    if (!last || Math.abs(last.x - point.x) > 1e-6 || Math.abs(last.y - point.y) > 1e-6) {
      deduped.push({ x: point.x, y: point.y });
    }
  }
  if (deduped.length <= 2) return deduped;
  const out: Point[] = [deduped[0]];
  for (let i = 1; i < deduped.length - 1; i += 1) {
    const a = out[out.length - 1];
    const b = deduped[i];
    const c = deduped[i + 1];
    const collinear =
      (Math.abs(a.x - b.x) < 1e-6 && Math.abs(b.x - c.x) < 1e-6) ||
      (Math.abs(a.y - b.y) < 1e-6 && Math.abs(b.y - c.y) < 1e-6);
    if (!collinear) out.push(b);
  }
  out.push(deduped[deduped.length - 1]);
  return out;
}

function orthogonalize(points: Point[]): Point[] {
  const out: Point[] = [];
  for (let i = 0; i < points.length; i += 1) {
    const point = points[i];
    if (out.length === 0) {
      out.push(point);
      continue;
    }
    const prev = out[out.length - 1];
    if (Math.abs(prev.x - point.x) > 1e-6 && Math.abs(prev.y - point.y) > 1e-6) {
      out.push({ x: point.x, y: prev.y });
    }
    out.push(point);
  }
  return simplifyOrthogonal(out);
}

function segmentIntersectsRect(a: Point, b: Point, rect: Rect): boolean {
  const minX = Math.min(a.x, b.x);
  const maxX = Math.max(a.x, b.x);
  const minY = Math.min(a.y, b.y);
  const maxY = Math.max(a.y, b.y);
  return minX < rect.x + rect.w && maxX > rect.x && minY < rect.y + rect.h && maxY > rect.y;
}

function segmentsCross(a: Point, b: Point, c: Point, d: Point): boolean {
  const aH = Math.abs(a.y - b.y) < 1e-6;
  const cH = Math.abs(c.y - d.y) < 1e-6;
  if (aH === cH) return false;
  const h1 = aH ? a : c;
  const h2 = aH ? b : d;
  const v1 = aH ? c : a;
  const v2 = aH ? d : b;
  const hMinX = Math.min(h1.x, h2.x);
  const hMaxX = Math.max(h1.x, h2.x);
  const vMinY = Math.min(v1.y, v2.y);
  const vMaxY = Math.max(v1.y, v2.y);
  const x = v1.x;
  const y = h1.y;
  return x > hMinX + 1e-6 && x < hMaxX - 1e-6 && y > vMinY + 1e-6 && y < vMaxY - 1e-6;
}

type SearchState = { xi: number; yi: number; dir: 0 | 1 | 2 };

/**
 * Obstacle-avoiding Manhattan router on a sparse Hanan grid. Cost is
 * distance + BEND_PENALTY per 90-degree turn + CROSSING_PENALTY per crossing.
 */
export function routeOrthogonal(
  source: Point,
  sourcePort: PortSide,
  target: Point,
  targetPort: PortSide,
  obstacles: Rect[],
  priorSegments: Array<[Point, Point]> = [],
): Point[] {
  const sStub = stubPoint(source, sourcePort);
  const tStub = stubPoint(target, targetPort);
  const inflated = obstacles.map((rect) => inflateRect(rect, OBSTACLE_MARGIN));
  const xs = new Set<number>([source.x, sStub.x, target.x, tStub.x]);
  const ys = new Set<number>([source.y, sStub.y, target.y, tStub.y]);
  for (const rect of inflated) {
    xs.add(rect.x);
    xs.add(rect.x + rect.w);
    ys.add(rect.y);
    ys.add(rect.y + rect.h);
  }
  // Add midlines between source and target so a simple route always exists.
  xs.add((sStub.x + tStub.x) / 2);
  ys.add((sStub.y + tStub.y) / 2);
  const xList = [...xs].sort((a, b) => a - b);
  const yList = [...ys].sort((a, b) => a - b);
  const xiOf = new Map(xList.map((value, index) => [value, index]));
  const yiOf = new Map(yList.map((value, index) => [value, index]));
  const startXi = xiOf.get(sStub.x)!;
  const startYi = yiOf.get(sStub.y)!;
  const goalXi = xiOf.get(tStub.x)!;
  const goalYi = yiOf.get(tStub.y)!;
  const keyOf = (state: SearchState) => `${state.xi}:${state.yi}:${state.dir}`;
  const blocked = (a: Point, b: Point): boolean => {
    for (const rect of inflated) {
      if (segmentIntersectsRect(a, b, rect)) return true;
    }
    return false;
  };
  const open: Array<{ state: SearchState; g: number; f: number; parent: string | null }> = [];
  const best = new Map<string, number>();
  const parents = new Map<string, string | null>();
  const states = new Map<string, SearchState>();
  const start: SearchState = { xi: startXi, yi: startYi, dir: 0 };
  open.push({ state: start, g: 0, f: 0, parent: null });
  best.set(keyOf(start), 0);
  states.set(keyOf(start), start);
  parents.set(keyOf(start), null);
  let goalKey: string | null = null;
  const heuristic = (xi: number, yi: number) =>
    Math.abs(xList[xi] - tStub.x) + Math.abs(yList[yi] - tStub.y);
  let guard = 0;
  while (open.length > 0 && guard < 200_000) {
    guard += 1;
    open.sort((a, b) => a.f - b.f || a.g - b.g);
    const current = open.shift()!;
    const currentKey = keyOf(current.state);
    if (current.g > (best.get(currentKey) ?? Infinity) + 1e-9) continue;
    if (current.state.xi === goalXi && current.state.yi === goalYi) {
      goalKey = currentKey;
      break;
    }
    const { xi, yi, dir } = current.state;
    const neighbors: Array<{ nxi: number; nyi: number; ndir: 1 | 2 }> = [];
    if (xi > 0) neighbors.push({ nxi: xi - 1, nyi: yi, ndir: 1 });
    if (xi < xList.length - 1) neighbors.push({ nxi: xi + 1, nyi: yi, ndir: 1 });
    if (yi > 0) neighbors.push({ nxi: xi, nyi: yi - 1, ndir: 2 });
    if (yi < yList.length - 1) neighbors.push({ nxi: xi, nyi: yi + 1, ndir: 2 });
    for (const neighbor of neighbors) {
      const a = { x: xList[xi], y: yList[yi] };
      const b = { x: xList[neighbor.nxi], y: yList[neighbor.nyi] };
      if (blocked(a, b)) continue;
      let step = Math.abs(a.x - b.x) + Math.abs(a.y - b.y);
      if (dir !== 0 && dir !== neighbor.ndir) step += BEND_PENALTY;
      for (const [p1, p2] of priorSegments) {
        if (segmentsCross(a, b, p1, p2)) step += CROSSING_PENALTY;
      }
      const nextState: SearchState = { xi: neighbor.nxi, yi: neighbor.nyi, dir: neighbor.ndir };
      const nextKey = keyOf(nextState);
      const nextG = current.g + step;
      if (nextG + 1e-9 < (best.get(nextKey) ?? Infinity)) {
        best.set(nextKey, nextG);
        parents.set(nextKey, currentKey);
        states.set(nextKey, nextState);
        open.push({
          state: nextState,
          g: nextG,
          f: nextG + heuristic(neighbor.nxi, neighbor.nyi),
          parent: currentKey,
        });
      }
    }
  }
  let middle: Point[];
  if (goalKey) {
    const keys: string[] = [];
    let cursor: string | null = goalKey;
    while (cursor) {
      keys.push(cursor);
      cursor = parents.get(cursor) ?? null;
    }
    keys.reverse();
    middle = keys.map((key) => {
      const state = states.get(key)!;
      return { x: xList[state.xi], y: yList[state.yi] };
    });
    middle[0] = sStub;
    middle[middle.length - 1] = tStub;
  } else {
    middle = [sStub, { x: tStub.x, y: sStub.y }, tStub];
  }
  const full = [source, ...middle, target];
  return simplifyOrthogonal(orthogonalize(full));
}

export function routeEdge(
  edge: CanvasEdge,
  assignment: PortAssignment,
  nodes: CanvasNode[],
  priorSegments: Array<[Point, Point]> = [],
): RoutedEdge {
  const waypoints = parseWaypoints(edge.waypoints_json);
  if (waypoints.length > 0) {
    const points = simplifyOrthogonal(
      orthogonalize([assignment.source, ...waypoints, assignment.target]),
    );
    return {
      id: edge.id,
      points,
      sourcePort: assignment.sourcePort,
      targetPort: assignment.targetPort,
      source: assignment.source,
      target: assignment.target,
    };
  }
  const sourceNode = nodes.find((node) => node.id === edge.source_id);
  const targetNode = nodes.find((node) => node.id === edge.target_id);
  const obstacles: Rect[] = [];
  for (const node of nodes) {
    if (node.id === edge.source_id || node.id === edge.target_id) continue;
    const rect = nodeRect(node);
    if (sourceNode && rectsIntersect(rect, nodeRect(sourceNode)) && sourceNode.zoom_level > node.zoom_level) continue;
    if (targetNode && rectsIntersect(rect, nodeRect(targetNode)) && targetNode.zoom_level > node.zoom_level) continue;
    obstacles.push(rect);
  }
  const points = routeOrthogonal(
    assignment.source,
    assignment.sourcePort,
    assignment.target,
    assignment.targetPort,
    obstacles,
    priorSegments,
  );
  return {
    id: edge.id,
    points,
    sourcePort: assignment.sourcePort,
    targetPort: assignment.targetPort,
    source: assignment.source,
    target: assignment.target,
  };
}

export function routeEdges(nodes: CanvasNode[], edges: CanvasEdge[]): RoutedEdge[] {
  const assignments = distributePorts(nodes, edges);
  const routed: RoutedEdge[] = [];
  const prior: Array<[Point, Point]> = [];
  for (const edge of edges) {
    const assignment = assignments.get(edge.id);
    if (!assignment) continue;
    const item = routeEdge(edge, assignment, nodes, prior);
    routed.push(item);
    for (let i = 0; i < item.points.length - 1; i += 1) {
      prior.push([item.points[i], item.points[i + 1]]);
    }
  }
  return routed;
}

/** True when every polyline segment is exactly horizontal or vertical. */
export function isStrictlyOrthogonal(points: Point[]): boolean {
  for (let i = 0; i < points.length - 1; i += 1) {
    const a = points[i];
    const b = points[i + 1];
    if (Math.abs(a.x - b.x) > 1e-6 && Math.abs(a.y - b.y) > 1e-6) return false;
  }
  return true;
}

export type WirePrimitive =
  | { kind: 0; x1: number; y1: number; x2: number; y2: number }
  | { kind: 1; cx: number; cy: number; r: number; quadrant: 0 | 1 | 2 | 3 }
  | { kind: 2; x: number; y: number; dir: PortSide };

/**
 * Decompose an orthogonal polyline into GPU primitives: trimmed straight
 * segments, analytical quarter-circle bends and arrowheads. Radius is clamped
 * to 45% of the shorter adjacent segment so short paths never fold.
 */
export function buildWireGeometry(
  points: Point[],
  options: { radius?: number; arrowStart?: boolean } = {},
): WirePrimitive[] {
  const simplified = simplifyOrthogonal(points);
  if (simplified.length < 2) return [];
  const primitives: WirePrimitive[] = [];
  const baseRadius = options.radius ?? BEND_RADIUS;
  if (!isStrictlyOrthogonal(simplified)) {
    throw new Error("wire points must be strictly orthogonal (horizontal or vertical)");
  }
  const segLengths: number[] = [];
  for (let i = 0; i < simplified.length - 1; i += 1) {
    const a = simplified[i];
    const b = simplified[i + 1];
    segLengths.push(Math.abs(b.x - a.x) + Math.abs(b.y - a.y));
  }
  const cornerRadius = new Map<number, number>();
  for (let i = 1; i < simplified.length - 1; i += 1) {
    const r = Math.min(baseRadius, segLengths[i - 1] * 0.45, segLengths[i] * 0.45);
    cornerRadius.set(i, r);
  }
  const dirOf = (a: Point, b: Point): Point => {
    const dx = Math.sign(b.x - a.x);
    const dy = Math.sign(b.y - a.y);
    return { x: dx, y: dy };
  };
  for (let i = 0; i < simplified.length - 1; i += 1) {
    const a = simplified[i];
    const b = simplified[i + 1];
    const dir = dirOf(a, b);
    const startTrim = cornerRadius.get(i) ?? 0;
    const endTrim = cornerRadius.get(i + 1) ?? 0;
    const trimmedLength = segLengths[i] - startTrim - endTrim;
    if (trimmedLength > 1e-6) {
      const x1 = a.x + dir.x * startTrim;
      const y1 = a.y + dir.y * startTrim;
      const x2 = b.x - dir.x * endTrim;
      const y2 = b.y - dir.y * endTrim;
      primitives.push({ kind: 0, x1, y1, x2, y2 });
    }
  }
  for (let i = 1; i < simplified.length - 1; i += 1) {
    const r = cornerRadius.get(i) ?? 0;
    if (r <= 1e-6) continue;
    const prev = simplified[i - 1];
    const corner = simplified[i];
    const next = simplified[i + 1];
    const inDir = dirOf(prev, corner);
    const outDir = dirOf(corner, next);
    if (inDir.x === outDir.x && inDir.y === outDir.y) continue;
    const a = { x: corner.x - inDir.x * r, y: corner.y - inDir.y * r };
    const b = { x: corner.x + outDir.x * r, y: corner.y + outDir.y * r };
    const center = { x: a.x + outDir.x * r, y: a.y + outDir.y * r };
    const sx = Math.sign(a.x - center.x + (b.x - center.x));
    const sy = Math.sign(a.y - center.y + (b.y - center.y));
    const quadrant: 0 | 1 | 2 | 3 = sx >= 0 ? (sy >= 0 ? 0 : 3) : sy >= 0 ? 1 : 2;
    primitives.push({ kind: 1, cx: center.x, cy: center.y, r, quadrant });
  }
  const last = simplified[simplified.length - 1];
  const lastPrev = simplified[simplified.length - 2];
  const lastDir = dirOf(lastPrev, last);
  const arrowDir = (): PortSide => {
    if (lastDir.x > 0) return "E";
    if (lastDir.x < 0) return "W";
    if (lastDir.y > 0) return "S";
    return "N";
  };
  primitives.push({ kind: 2, x: last.x, y: last.y, dir: arrowDir() });
  if (options.arrowStart) {
    const firstDir = dirOf(simplified[1], simplified[0]);
    const reverseDir = (): PortSide => {
      if (firstDir.x > 0) return "E";
      if (firstDir.x < 0) return "W";
      if (firstDir.y > 0) return "S";
      return "N";
    };
    primitives.push({ kind: 2, x: simplified[0].x, y: simplified[0].y, dir: reverseDir() });
  }
  return primitives;
}

/**
 * Drag an interior segment perpendicular to its axis while keeping every
 * remaining corner strictly 90 degrees.
 */
export function nudgeSegment(points: Point[], segmentIndex: number, delta: number): Point[] {
  const simplified = simplifyOrthogonal(points);
  if (segmentIndex <= 0 || segmentIndex >= simplified.length - 2) return simplified;
  const next = simplified.map((point) => ({ ...point }));
  const a = next[segmentIndex];
  const b = next[segmentIndex + 1];
  const horizontal = Math.abs(a.y - b.y) < 1e-6;
  if (horizontal) {
    a.y += delta;
    b.y += delta;
  } else {
    a.x += delta;
    b.x += delta;
  }
  return next;
}
