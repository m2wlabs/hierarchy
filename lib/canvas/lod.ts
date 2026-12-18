import type { CanvasNode, GraphKind, ZoomLevel } from "./types";

export const Z0_MAX = 0.35;
export const Z1_MAX = 0.75;
export const Z2_MAX = 1.35;

/** Map camera zoom to one of the four semantic zoom levels. */
export function zoomLevelFor(zoom: number): ZoomLevel {
  if (zoom < Z0_MAX) return 0;
  if (zoom < Z1_MAX) return 1;
  if (zoom <= Z2_MAX) return 2;
  return 3;
}

export function zoomLevelLabel(level: ZoomLevel): string {
  return ["Z0 · Systems", "Z1 · Modules", "Z2 · Files", "Z3 · Contracts"][level];
}

/** Which node zoom levels are visible at a camera zoom level. */
export function visibleNodeZoomLevels(zoom: number): ZoomLevel[] {
  const level = zoomLevelFor(zoom);
  switch (level) {
    case 0:
      return [0];
    case 1:
      return [0, 1];
    case 2:
      return [0, 1, 2];
    case 3:
      return [0, 1, 2, 3];
  }
}

export function isNodeVisibleAtZoom(node: CanvasNode, zoom: number): boolean {
  return visibleNodeZoomLevels(zoom).includes(node.zoom_level);
}

/**
 * Edge visibility rule: Z0/Z1 edges always show at low zoom; at Z2/Z3 only
 * selected, hovered, traced or drifted edges render to avoid clutter.
 */
export function isEdgeVisibleAtZoom(options: {
  zoom: number;
  sourceZoom: number;
  targetZoom: number;
  highlighted: boolean;
  drift: boolean;
}): boolean {
  const level = zoomLevelFor(options.zoom);
  if (options.drift || options.highlighted) return true;
  if (level <= 1) return true;
  const lowLevelEdge = Math.min(options.sourceZoom, options.targetZoom) <= 1;
  if (level === 2) return lowLevelEdge;
  return false;
}

/** In Overlay mode, show unbuilt blueprint shells plus mapped live boxes. */
export function overlayVisibility(options: {
  kind: GraphKind;
  mode: "blueprint" | "live" | "overlay";
  mappedState: string;
}): "hidden" | "solid" | "ghost" {
  if (options.mode === "blueprint") return options.kind === "blueprint" ? "solid" : "hidden";
  if (options.mode === "live") return options.kind === "live" ? "solid" : "hidden";
  if (options.kind === "blueprint") return "ghost";
  if (options.kind === "live") {
    return options.mappedState === "unmapped" ? "ghost" : "solid";
  }
  return "hidden";
}
