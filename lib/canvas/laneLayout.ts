import { LANE_ORDER, type CanvasNode, type Lane, type Rect } from "./types";

export const LANE_WIDTH = 360;
export const LANE_GAP = 120;
export const LANE_TOP = 140;
export const ROW_GAP = 32;

export function laneColumn(lane: string | null | undefined): number {
  const index = LANE_ORDER.indexOf((lane ?? "service") as Lane);
  return index < 0 ? 3 : index;
}

export function laneVisibleNodes(nodes: CanvasNode[], respectPins: boolean): CanvasNode[] {
  const children = new Map<string, CanvasNode[]>();
  for (const node of nodes) {
    if (!node.parent_id) continue;
    const list = children.get(node.parent_id) ?? [];
    list.push(node);
    children.set(node.parent_id, list);
  }
  void children;
  void respectPins;
  return nodes;
}

function sortNodes(a: CanvasNode, b: CanvasNode): number {
  return (
    a.zoom_level - b.zoom_level ||
    (a.lane ?? "service").localeCompare(b.lane ?? "service") ||
    a.label.localeCompare(b.label) ||
    a.id.localeCompare(b.id)
  );
}

/**
 * Deterministic left-to-right lane auto-arrangement. Pinned nodes keep their
 * exact rectangle when `respectPins` is true; child nodes pack inside the
 * nearest parent container's lane column.
 */
export function autoLayout(nodes: CanvasNode[], respectPins = true): CanvasNode[] {
  const sorted = [...nodes].sort(sortNodes);
  const result = new Map<string, CanvasNode>();
  const columns = new Map<number, { cursorY: number }>();
  const parentById = new Map(sorted.map((node) => [node.id, node]));

  // Place top-level systems/modules first so children can pack below them.
  for (const node of sorted) {
    if (node.pinned && respectPins) {
      result.set(node.id, node);
    }
  }

  for (const node of sorted) {
    if (result.has(node.id)) continue;
    const parent = node.parent_id ? parentById.get(node.parent_id) : null;
    const lane = node.lane ?? parent?.lane ?? "service";
    const column = laneColumn(lane);
    const zoom = node.zoom_level;
    const x = parent && !parent.pinned
      ? (result.get(parent.id)?.x ?? parent.x ?? column * (LANE_WIDTH + LANE_GAP)) + 28 + zoom * 8
      : column * (LANE_WIDTH + LANE_GAP) + zoom * 24;
    const baseY = parent
      ? (result.get(parent.id)?.y ?? parent.y ?? LANE_TOP) + 92 + zoom * 28
      : LANE_TOP + zoom * 44;
    const state = columns.get(column) ?? { cursorY: baseY };
    const y = Math.max(state.cursorY, baseY);
    const w = node.w ?? (240 + zoom * 44);
    const h = node.h ?? (104 + zoom * 26);
    const next = { ...node, lane, x, y, w, h };
    result.set(node.id, next);
    columns.set(column, { cursorY: y + h + ROW_GAP + zoom * 8 });
  }
  return sorted.map((node) => result.get(node.id)!);
}

/** Pack child nodes deterministically inside a parent rectangle. */
export function packChildren(parent: Rect, children: CanvasNode[], padding = 20): Map<string, Rect> {
  const out = new Map<string, Rect>();
  const sorted = [...children].sort(sortNodes);
  let x = parent.x + padding;
  let y = parent.y + padding + 26;
  let rowHeight = 0;
  for (const child of sorted) {
    const w = child.w ?? 200;
    const h = child.h ?? 84;
    if (x + w > parent.x + parent.w - padding && x > parent.x + padding) {
      x = parent.x + padding;
      y += rowHeight + 16;
      rowHeight = 0;
    }
    out.set(child.id, { x, y, w, h });
    x += w + 16;
    rowHeight = Math.max(rowHeight, h);
  }
  return out;
}

/** Source lane drives the port selection: left-to-right flows E -> W. */
export function defaultPorts(
  source: CanvasNode,
  target: CanvasNode,
): { source_port: "N" | "S" | "E" | "W"; target_port: "N" | "S" | "E" | "W" } {
  const sCol = laneColumn(source.lane);
  const tCol = laneColumn(target.lane);
  if (tCol > sCol) return { source_port: "E", target_port: "W" };
  if (tCol < sCol) return { source_port: "S", target_port: "S" };
  if (source.id === target.id) return { source_port: "E", target_port: "E" };
  if ((source.y ?? 0) <= (target.y ?? 0)) return { source_port: "S", target_port: "N" };
  return { source_port: "N", target_port: "S" };
}
