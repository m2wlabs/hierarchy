import type { Camera, Point, Rect } from "./types";

export const MIN_ZOOM = 0.05;
export const MAX_ZOOM = 8;

export function clampZoom(zoom: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

export function createCamera(viewportWidth = 1280, viewportHeight = 720): Camera {
  return { x: 0, y: 0, zoom: 1, viewportWidth, viewportHeight };
}

export function worldToScreen(camera: Camera, point: Point): Point {
  return {
    x: (point.x - camera.x) * camera.zoom,
    y: (point.y - camera.y) * camera.zoom,
  };
}

export function screenToWorld(camera: Camera, point: Point): Point {
  return {
    x: point.x / camera.zoom + camera.x,
    y: point.y / camera.zoom + camera.y,
  };
}

/** Pan by a screen-space delta (pixels). */
export function panBy(camera: Camera, dxScreen: number, dyScreen: number): Camera {
  return {
    ...camera,
    x: camera.x - dxScreen / camera.zoom,
    y: camera.y - dyScreen / camera.zoom,
  };
}

/** Zoom keeping the world point under the cursor fixed. */
export function zoomAt(camera: Camera, screenPoint: Point, factor: number): Camera {
  const nextZoom = clampZoom(camera.zoom * factor);
  const before = screenToWorld(camera, screenPoint);
  const x = before.x - screenPoint.x / nextZoom;
  const y = before.y - screenPoint.y / nextZoom;
  return { ...camera, zoom: nextZoom, x, y };
}

export function boundsOf(rects: Rect[]): Rect | null {
  if (rects.length === 0) return null;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const rect of rects) {
    minX = Math.min(minX, rect.x);
    minY = Math.min(minY, rect.y);
    maxX = Math.max(maxX, rect.x + rect.w);
    maxY = Math.max(maxY, rect.y + rect.h);
  }
  return { x: minX, y: minY, w: maxX - minX, h: maxY - minY };
}

/** Fit world bounds into the viewport with padding and return a camera. */
export function fitToBounds(
  bounds: Rect | null,
  viewportWidth: number,
  viewportHeight: number,
  padding = 64,
): Camera {
  if (!bounds || bounds.w <= 0 || bounds.h <= 0) {
    return { x: 0, y: 0, zoom: 1, viewportWidth, viewportHeight };
  }
  const availableW = Math.max(1, viewportWidth - padding * 2);
  const availableH = Math.max(1, viewportHeight - padding * 2);
  const zoom = clampZoom(Math.min(availableW / bounds.w, availableH / bounds.h, 1.4));
  const x = bounds.x + bounds.w / 2 - viewportWidth / (2 * zoom);
  const y = bounds.y + bounds.h / 2 - viewportHeight / (2 * zoom);
  return { x, y, zoom, viewportWidth, viewportHeight };
}

/** Center the camera on a world point. */
export function centerOn(
  camera: Camera,
  point: Point,
  zoom = camera.zoom,
): Camera {
  return {
    ...camera,
    zoom: clampZoom(zoom),
    x: point.x - camera.viewportWidth / (2 * clampZoom(zoom)),
    y: point.y - camera.viewportHeight / (2 * clampZoom(zoom)),
  };
}
