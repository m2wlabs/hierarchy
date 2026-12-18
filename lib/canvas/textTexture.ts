import type { IconDto } from "@/lib/hub/bindings/IconDto";

export const MAX_CANVAS_FONT_SIZE = 256;
export const MAX_TEXT_CACHE_BYTES = 16 * 1024 * 1024;
export const MAX_ICON_CACHE_BYTES = 48 * 1024 * 1024;

export type TextRasterOptions = {
  fontSize?: number;
  fontWeight?: number;
  color?: string;
  padding?: number;
  maxWidth?: number;
  align?: "left" | "center";
};

/** Generic byte-budgeted LRU used by both text and icon texture caches. */
export class TextureLru<T extends { bytes: number }> {
  private readonly entries = new Map<string, T>();
  private totalBytes = 0;
  readonly maxBytes: number;

  constructor(maxBytes: number) {
    this.maxBytes = maxBytes;
  }

  get size(): number {
    return this.entries.size;
  }

  get bytes(): number {
    return this.totalBytes;
  }

  has(key: string): boolean {
    return this.entries.has(key);
  }

  get(key: string): T | undefined {
    const value = this.entries.get(key);
    if (!value) return undefined;
    // Refresh recency.
    this.entries.delete(key);
    this.entries.set(key, value);
    return value;
  }

  set(key: string, value: T): void {
    const existing = this.entries.get(key);
    if (existing) {
      this.totalBytes -= existing.bytes;
      this.entries.delete(key);
    }
    this.entries.set(key, value);
    this.totalBytes += value.bytes;
    this.evict();
  }

  delete(key: string): void {
    const existing = this.entries.get(key);
    if (!existing) return;
    this.entries.delete(key);
    this.totalBytes -= existing.bytes;
  }

  clear(): void {
    this.entries.clear();
    this.totalBytes = 0;
  }

  keys(): string[] {
    return [...this.entries.keys()];
  }

  private evict(): void {
    while (this.totalBytes > this.maxBytes && this.entries.size > 0) {
      const oldestKey = this.entries.keys().next().value as string | undefined;
      if (oldestKey === undefined) break;
      this.delete(oldestKey);
    }
  }
}

export type TextAtlasEntry = {
  key: string;
  canvas: HTMLCanvasElement | OffscreenCanvas;
  width: number;
  height: number;
  bytes: number;
  fontDrawScale: number;
};

export function estimateTextureBytes(width: number, height: number): number {
  // RGBA8 plus ~33% for the mipmap chain.
  return Math.ceil(width * height * 4 * 1.3334);
}

/**
 * Rasterize text onto an offscreen 2D canvas. This is the ONLY permitted 2D
 * canvas boundary: the result is uploaded into a WebGL2 texture and drawn by
 * shader quads, never composited into the viewport.
 */
export function rasterizeText(
  text: string,
  options: TextRasterOptions = {},
): TextAtlasEntry {
  const fontSize = Math.min(MAX_CANVAS_FONT_SIZE, options.fontSize ?? 28);
  const fontWeight = options.fontWeight ?? 500;
  const padding = options.padding ?? 8;
  const maxWidth = options.maxWidth ?? 420;
  const font = `${fontWeight} ${fontSize}px "Inter", "Segoe UI", system-ui, sans-serif`;
  const key = `${text}|${font}|${options.color ?? "#001010"}|${maxWidth}`;
  const canvas = typeof OffscreenCanvas !== "undefined"
    ? new OffscreenCanvas(8, 8)
    : document.createElement("canvas");
  const ctx = canvas.getContext("2d") as
    | CanvasRenderingContext2D
    | OffscreenCanvasRenderingContext2D
    | null;
  if (!ctx) {
    return {
      key,
      canvas,
      width: 1,
      height: 1,
      bytes: 8,
      fontDrawScale: 1,
    };
  }
  ctx.font = font;
  const metrics = ctx.measureText(text);
  const width = Math.max(
    2,
    Math.ceil(Math.min(maxWidth, metrics.width) + padding * 2),
  );
  const height = Math.ceil(fontSize * 1.45 + padding * 2);
  canvas.width = width;
  canvas.height = height;
  const draw = canvas.getContext("2d") as
    | CanvasRenderingContext2D
    | OffscreenCanvasRenderingContext2D
    | null;
  if (!draw) throw new Error("2D context unavailable after resize");
  draw.clearRect(0, 0, width, height);
  draw.font = font;
  draw.textBaseline = "middle";
  draw.fillStyle = options.color ?? "#001010";
  draw.fillText(text, padding, height / 2, maxWidth);
  const fontDrawScale = fontSize / MAX_CANVAS_FONT_SIZE;
  return {
    key,
    canvas,
    width,
    height,
    bytes: estimateTextureBytes(width, height),
    fontDrawScale,
  };
}

export class TextTextureCache {
  readonly lru = new TextureLru<TextAtlasEntry>(MAX_TEXT_CACHE_BYTES);

  get(text: string, options?: TextRasterOptions): TextAtlasEntry {
    const probe = rasterizeText(text, options);
    const cached = this.lru.get(probe.key);
    if (cached) return cached;
    this.lru.set(probe.key, probe);
    return probe;
  }

  clear(): void {
    this.lru.clear();
  }
}

export function resolveSvgMarkup(icon: IconDto): string {
  const body = icon.svg_body ?? "";
  if (body.trimStart().startsWith("<svg")) return body;
  const viewBox = icon.view_box ?? "0 0 24 24";
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${viewBox}" width="64" height="64">${body}</svg>`;
}

/** Bucket an icon raster size into the supported power-of-two texture sizes. */
export function pickIconBucket(requested: number): 256 | 512 | 1024 {
  if (requested <= 256) return 256;
  if (requested <= 512) return 512;
  return 1024;
}

export type IconCachedCanvas = {
  key: string;
  canvas: HTMLCanvasElement | OffscreenCanvas;
  bytes: number;
  bucket: 256 | 512 | 1024;
  palette: boolean;
  ready: boolean;
};

export class IconTextureCache {
  readonly lru = new TextureLru<IconCachedCanvas>(MAX_ICON_CACHE_BYTES);
  private readonly pending = new Set<string>();

  get size(): number {
    return this.lru.size;
  }

  peek(library: string, name: string): IconCachedCanvas | undefined {
    return this.lru.get(`${library}:${name}`);
  }

  /** Load and rasterize an SVG into a cached canvas; calls onReady once ready. */
  request(icon: IconDto, onReady?: () => void): IconCachedCanvas | undefined {
    const key = `${icon.library}:${icon.name}`;
    const cached = this.lru.get(key);
    if (cached) return cached;
    if (typeof window === "undefined" || typeof Image === "undefined") return undefined;
    if (this.pending.has(key)) return undefined;
    this.pending.add(key);
    const bucket = pickIconBucket(icon.palette ? 64 : 64);
    const canvas = document.createElement("canvas");
    canvas.width = 64;
    canvas.height = 64;
    const entry: IconCachedCanvas = {
      key,
      canvas,
      bytes: estimateTextureBytes(bucket, bucket),
      bucket,
      palette: icon.palette,
      ready: false,
    };
    const image = new Image();
    image.onload = () => {
      const ctx = canvas.getContext("2d");
      if (ctx) {
        ctx.clearRect(0, 0, 64, 64);
        ctx.drawImage(image, 0, 0, 64, 64);
        entry.ready = true;
        this.lru.set(key, entry);
        onReady?.();
      }
      this.pending.delete(key);
    };
    image.onerror = () => {
      this.pending.delete(key);
    };
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(resolveSvgMarkup(icon))}`;
    return undefined;
  }

  clear(): void {
    this.lru.clear();
    this.pending.clear();
  }
}

/** Select the largest useful mip level bucket without exceeding the cache. */
export function jsonKeysWithBudget<T>(items: Record<string, T>, maxKeys: number): string[] {
  return Object.keys(items).slice(0, Math.max(0, maxKeys));
}
