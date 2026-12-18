import type { Point, Rect } from "./types";

export type IndexedRect = { id: string; rect: Rect };

/** Uniform-grid spatial index for fast culling and hit tests. */
export class SpatialIndex {
  readonly cellSize: number;
  private readonly cells = new Map<string, IndexedRect[]>();

  constructor(cellSize = 320) {
    this.cellSize = Math.max(32, cellSize);
  }

  private keysFor(rect: Rect): string[] {
    const minX = Math.floor(rect.x / this.cellSize);
    const minY = Math.floor(rect.y / this.cellSize);
    const maxX = Math.floor((rect.x + rect.w) / this.cellSize);
    const maxY = Math.floor((rect.y + rect.h) / this.cellSize);
    const keys: string[] = [];
    for (let x = minX; x <= maxX; x += 1) {
      for (let y = minY; y <= maxY; y += 1) {
        keys.push(`${x}:${y}`);
      }
    }
    return keys;
  }

  insert(item: IndexedRect): void {
    for (const key of this.keysFor(item.rect)) {
      const bucket = this.cells.get(key);
      if (bucket) {
        if (!bucket.some((existing) => existing.id === item.id)) bucket.push(item);
      } else {
        this.cells.set(key, [item]);
      }
    }
  }

  rebuild(items: IndexedRect[]): void {
    this.cells.clear();
    for (const item of items) this.insert(item);
  }

  query(rect: Rect): IndexedRect[] {
    const seen = new Map<string, IndexedRect>();
    for (const key of this.keysFor(rect)) {
      for (const item of this.cells.get(key) ?? []) {
        if (rectsIntersect(rect, item.rect)) seen.set(item.id, item);
      }
    }
    return [...seen.values()];
  }

  hitTest(point: Point): IndexedRect | null {
    const key = `${Math.floor(point.x / this.cellSize)}:${Math.floor(point.y / this.cellSize)}`;
    const bucket = this.cells.get(key) ?? [];
    // Topmost (last inserted) wins when boxes overlap.
    for (let i = bucket.length - 1; i >= 0; i -= 1) {
      const item = bucket[i];
      if (pointInRect(point, item.rect)) return item;
    }
    return null;
  }

  get size(): number {
    return this.cells.size;
  }
}

export function pointInRect(point: Point, rect: Rect, margin = 0): boolean {
  return (
    point.x >= rect.x - margin &&
    point.x <= rect.x + rect.w + margin &&
    point.y >= rect.y - margin &&
    point.y <= rect.y + rect.h + margin
  );
}

export function rectsIntersect(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
}

export function inflateRect(rect: Rect, margin: number): Rect {
  return {
    x: rect.x - margin,
    y: rect.y - margin,
    w: rect.w + margin * 2,
    h: rect.h + margin * 2,
  };
}

export function pointSegmentDistance(point: Point, a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const lengthSq = dx * dx + dy * dy;
  if (lengthSq === 0) return Math.hypot(point.x - a.x, point.y - a.y);
  let t = ((point.x - a.x) * dx + (point.y - a.y) * dy) / lengthSq;
  t = Math.max(0, Math.min(1, t));
  return Math.hypot(point.x - (a.x + t * dx), point.y - (a.y + t * dy));
}

export function distanceToPolyline(point: Point, points: Point[]): number {
  if (points.length < 2) return Infinity;
  let best = Infinity;
  for (let i = 0; i < points.length - 1; i += 1) {
    best = Math.min(best, pointSegmentDistance(point, points[i], points[i + 1]));
  }
  return best;
}

/** Hit test an orthogonal polyline within a screen-space tolerance (world units). */
export function hitTestPolyline(
  point: Point,
  points: Point[],
  tolerance: number,
): { index: number; distance: number } | null {
  let best: { index: number; distance: number } | null = null;
  for (let i = 0; i < points.length - 1; i += 1) {
    const distance = pointSegmentDistance(point, points[i], points[i + 1]);
    if (distance <= tolerance && (!best || distance < best.distance)) {
      best = { index: i, distance };
    }
  }
  return best;
}
