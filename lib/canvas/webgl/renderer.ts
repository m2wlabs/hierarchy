import type { IconDto } from "@/lib/hub/bindings/IconDto";
import {
  buildWireGeometry,
  type RoutedEdge,
  type WirePrimitive,
} from "../orthogonalRouter";
import { isEdgeVisibleAtZoom, isNodeVisibleAtZoom, overlayVisibility, zoomLevelFor } from "../lod";
import {
  IconTextureCache,
  TextTextureCache,
  rasterizeText,
} from "../textTexture";
import {
  DARK_BLUEPRINT_THEME,
  LANE_LABELS,
  LANE_ORDER,
  LIGHT_THEME,
  nodeRect,
  statusColor,
  type Camera,
  type CanvasEdge,
  type CanvasMode,
  type CanvasNode,
  type CanvasViolation,
  type ThemeTokens,
} from "../types";
import { edgeIdsWithDrift, nodesWithDrift, type LocalTrace } from "../pathTracer";
import { AtlasProgram, ATLAS_STRIDE_FLOATS } from "./atlasProgram";
import { BoxProgram, BOX_STRIDE_FLOATS } from "./boxProgram";
import { GridProgram } from "./gridProgram";
import { WireProgram, WIRE_STRIDE_FLOATS } from "./wireProgram";

export type RenderInput = {
  mode: CanvasMode;
  camera: Camera;
  themeName?: "light" | "dark";
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  routed: RoutedEdge[];
  violations: CanvasViolation[];
  selectedId: string | null;
  hoverId: string | null;
  trace: LocalTrace | null;
  icons?: Map<string, IconDto>;
  iconCache?: IconTextureCache;
  onIconReady?: () => void;
  marquee?: { x: number; y: number; w: number; h: number } | null;
  connecting?: { from: { x: number; y: number }; to: { x: number; y: number } } | null;
};

type TextPacker = {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  x: number;
  y: number;
  rowHeight: number;
  width: number;
  height: number;
};

const FALLBACK_ATLAS_SIZE = 2048;

function makePacker(): TextPacker {
  const canvas = document.createElement("canvas");
  canvas.width = FALLBACK_ATLAS_SIZE;
  canvas.height = FALLBACK_ATLAS_SIZE;
  const ctx = canvas.getContext("2d")!;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  return { canvas, ctx, x: 2, y: 2, rowHeight: 0, width: canvas.width, height: canvas.height };
}

function packRect(
  packer: TextPacker,
  width: number,
  height: number,
): { x: number; y: number; w: number; h: number } | null {
  if (width > packer.width - 4) return null;
  if (packer.x + width + 2 > packer.width) {
    packer.x = 2;
    packer.y += packer.rowHeight + 2;
    packer.rowHeight = 0;
  }
  if (packer.y + height + 2 > packer.height) return null;
  const out = { x: packer.x, y: packer.y, w: width, h: height };
  packer.x += width + 2;
  packer.rowHeight = Math.max(packer.rowHeight, height);
  return out;
}

function pushBox(
  out: number[],
  rect: [number, number, number, number],
  fill: [number, number, number, number],
  stroke: [number, number, number, number],
  params: [number, number, number, number],
): void {
  out.push(...rect, ...fill, ...stroke, ...params);
}

function withAlpha(
  color: [number, number, number, number],
  alpha: number,
): [number, number, number, number] {
  return [color[0], color[1], color[2], color[3] * alpha];
}

function arrowAngle(dir: "N" | "S" | "E" | "W"): number {
  switch (dir) {
    case "E":
      return 0;
    case "S":
      return Math.PI / 2;
    case "W":
      return Math.PI;
    case "N":
      return -Math.PI / 2;
  }
}

function pushWirePrimitive(
  out: number[],
  primitive: WirePrimitive,
  color: [number, number, number, number],
  width: number,
  dashPeriod: number,
  zoom: number,
): void {
  const pad = width + 4 / zoom;
  if (primitive.kind === 0) {
    const minX = Math.min(primitive.x1, primitive.x2) - pad;
    const minY = Math.min(primitive.y1, primitive.y2) - pad;
    const maxX = Math.max(primitive.x1, primitive.x2) + pad;
    const maxY = Math.max(primitive.y1, primitive.y2) + pad;
    out.push(
      minX,
      minY,
      Math.max(1e-4, maxX - minX),
      Math.max(1e-4, maxY - minY),
      0,
      primitive.x1,
      primitive.y1,
      primitive.x2,
      primitive.y2,
      ...color,
      width,
      dashPeriod,
      0,
      0,
    );
  } else if (primitive.kind === 1) {
    const r = primitive.r;
    const min = -r - pad;
    const size = (r + pad) * 2;
    out.push(
      primitive.cx + min,
      primitive.cy + min,
      size,
      size,
      1,
      primitive.cx,
      primitive.cy,
      r,
      primitive.quadrant,
      ...color,
      width,
      dashPeriod,
      0,
      0,
    );
  } else {
    const size = Math.max(9 / zoom, 7) * 1.25;
    out.push(
      primitive.x - size - pad,
      primitive.y - size - pad,
      size * 2 + pad * 2,
      size * 2 + pad * 2,
      2,
      primitive.x,
      primitive.y,
      arrowAngle(primitive.dir),
      size,
      ...color,
      width,
      dashPeriod,
      0,
      0,
    );
  }
}

export class CanvasRenderer {
  readonly canvas: HTMLCanvasElement;
  private gl: WebGL2RenderingContext | null = null;
  private grid: GridProgram | null = null;
  private boxes: BoxProgram | null = null;
  private wires: WireProgram | null = null;
  private atlasProgram: AtlasProgram | null = null;
  private packer: TextPacker | null = null;
  private lastAtlasSource = "";
  private textCache = new TextTextureCache();
  private defaultIconCache = new IconTextureCache();
  private lost = false;
  private disposed = false;
  private readonly onLost: (event: Event) => void;
  private readonly onRestored: () => void;
  contextLossCount = 0;

  get available(): boolean {
    return this.gl !== null;
  }

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.onLost = (event: Event) => {
      event.preventDefault();
      this.lost = true;
      this.contextLossCount += 1;
    };
    this.onRestored = () => {
      this.lost = false;
      this.initGl();
    };
    canvas.addEventListener("webglcontextlost", this.onLost);
    canvas.addEventListener("webglcontextrestored", this.onRestored);
    try {
      this.initGl();
    } catch {
      // Headless or software-blocked environments have no WebGL2; the page
      // shows an explicit fallback instead of crashing.
      this.gl = null;
    }
  }

  private initGl(): void {
    if (this.gl) return;
    let gl: WebGL2RenderingContext | null = null;
    try {
      gl = this.canvas.getContext("webgl2", {
        antialias: true,
        alpha: false,
        premultipliedAlpha: true,
        preserveDrawingBuffer: false,
      });
    } catch {
      gl = null;
    }
    if (!gl) return;
    this.gl = gl;
    this.grid = new GridProgram(gl);
    this.boxes = new BoxProgram(gl);
    this.wires = new WireProgram(gl);
    this.atlasProgram = new AtlasProgram(gl);
    this.packer = makePacker();
    this.lastAtlasSource = "";
    this.textCache = new TextTextureCache();
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.DEPTH_TEST);
  }

  resize(cssWidth: number, cssHeight: number): void {
    const dpr = Math.min(2, typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1);
    const width = Math.max(1, Math.round(cssWidth * dpr));
    const height = Math.max(1, Math.round(cssHeight * dpr));
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
    }
  }

  private atlasQuad(
    out: number[],
    packer: TextPacker,
    sprite: { x: number; y: number; w: number; h: number },
    world: [number, number, number, number],
    tint: [number, number, number, number],
    palette: boolean,
  ): void {
    const u0 = sprite.x / packer.width;
    const u1 = (sprite.x + sprite.w) / packer.width;
    // WebGL texture V=0 is the bottom; canvas Y=0 is the top.
    const v0 = 1 - sprite.y / packer.height;
    const v1 = 1 - (sprite.y + sprite.h) / packer.height;
    out.push(...world, u0, v0, u1, v1, ...tint, 0, 0, 0, palette ? 1 : 0);
  }

  render(input: RenderInput): void {
    if (this.disposed || this.lost) return;
    if (!this.gl) this.initGl();
    const gl = this.gl;
    if (!gl || !this.grid || !this.boxes || !this.wires || !this.atlasProgram || !this.packer) {
      return;
    }
    const theme: ThemeTokens =
      input.themeName === "dark" ? DARK_BLUEPRINT_THEME : LIGHT_THEME;
    const camera = input.camera;
    this.resize(camera.viewportWidth, camera.viewportHeight);
    const dpr = this.canvas.width / Math.max(1, camera.viewportWidth);
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(...theme.background);
    gl.clear(gl.COLOR_BUFFER_BIT);

    const zoom = camera.zoom;
    const viewport: [number, number] = [camera.viewportWidth, camera.viewportHeight];
    const cameraUniform: [number, number, number, number] = [camera.x, camera.y, zoom, 0];
    this.grid.draw(cameraUniform, viewport, {
      bg: theme.background,
      minor: withAlpha(theme.grid, 0.95),
      major: withAlpha(theme.gridMajor, 0.95),
    });

    const boxData: number[] = [];
    const wireData: number[] = [];
    const atlasData: number[] = [];
    const packer = this.packer;
    packer.x = 2;
    packer.y = 2;
    packer.rowHeight = 0;
    packer.ctx.clearRect(0, 0, packer.width, packer.height);

    const addText = (
      text: string,
      x: number,
      y: number,
      options: { size: number; maxWidth: number; tint: [number, number, number, number]; weight?: number },
    ): void => {
      if (!text.trim()) return;
      const raster = rasterizeText(text, {
        fontSize: options.size,
        fontWeight: options.weight ?? 500,
        color: "#ffffff",
        padding: 4,
        maxWidth: options.maxWidth,
      });
      const ctx = raster.canvas.getContext("2d") as
        | CanvasRenderingContext2D
        | OffscreenCanvasRenderingContext2D
        | null;
      if (ctx) {
        // Tint the white rasterizer output by re-drawing with source-in.
        const tinted = document.createElement("canvas");
        tinted.width = raster.width;
        tinted.height = raster.height;
        const tctx = tinted.getContext("2d");
        if (tctx) {
          tctx.drawImage(raster.canvas as CanvasImageSource, 0, 0);
          tctx.globalCompositeOperation = "source-in";
          tctx.fillStyle = `rgba(255,255,255,1)`;
          tctx.fillRect(0, 0, raster.width, raster.height);
          const sprite = packRect(packer, raster.width, raster.height);
          if (sprite) {
            packer.ctx.drawImage(tinted, sprite.x, sprite.y);
            // Draw the text again onto the atlas for crisp glyphs.
            packer.ctx.save();
            packer.ctx.font = `${options.weight ?? 500} ${options.size}px "Inter", "Segoe UI", system-ui, sans-serif`;
            packer.ctx.textBaseline = "middle";
            packer.ctx.fillStyle = "#ffffff";
            packer.ctx.fillText(text, sprite.x + 4, sprite.y + sprite.h / 2, options.maxWidth);
            packer.ctx.restore();
            const worldH = (options.size / 22) * 15;
            const worldW = worldH * (sprite.w / Math.max(1, sprite.h));
            this.atlasQuad(
              atlasData,
              packer,
              sprite,
              [x, y - worldH / 2, worldW, worldH],
              options.tint,
              false,
            );
          }
        }
      }
      this.textCache.get(text, { fontSize: options.size, color: "#ffffff" });
    };

    // Lane strips + headers, drawn in the visible world window.
    const worldLeft = camera.x;
    const worldTop = camera.y;
    const worldW = camera.viewportWidth / zoom;
    const worldH = camera.viewportHeight / zoom;
    const laneWidth = 360;
    const laneGap = 120;
    const laneStep = laneWidth + laneGap;
    LANE_ORDER.forEach((lane, index) => {
      const x = index * laneStep - 28;
      pushBox(
        boxData,
        [x, worldTop + 34 / zoom, laneWidth + 32, worldH - 68 / zoom],
        withAlpha(theme.background, theme.name === "dark" ? 0.4 : 0.45),
        [0, 0, 0, 0],
        [0, 0, 0, 5],
      );
      addText(LANE_LABELS[lane], x + 14, worldTop + 22 / zoom, {
        size: 20,
        maxWidth: 260,
        tint: withAlpha(theme.textMuted, 0.95),
        weight: 600,
      });
    });
    void worldLeft;
    void worldW;

    const visibleNodeIds = new Set<string>();
    const renderedNodes: Array<{ node: CanvasNode; ghost: boolean; dimmed: boolean }> = [];
    for (const node of input.nodes) {
      if (input.mode !== "overlay" && !isNodeVisibleAtZoom(node, zoom)) continue;
      let ghost = false;
      if (input.mode === "overlay") {
        const visibility = overlayVisibility({
          kind: node.graph_kind,
          mode: input.mode,
          mappedState: node.mapped_state,
        });
        if (visibility === "hidden") continue;
        ghost = visibility === "ghost";
      }
      visibleNodeIds.add(node.id);
      renderedNodes.push({ node, ghost, dimmed: false });
    }
    // Dim nodes outside an active path trace.
    const traceActive = Boolean(input.trace && input.trace.visited.size > 0);
    for (const item of renderedNodes) {
      item.dimmed = traceActive && !input.trace!.visited.has(item.node.id);
    }

    const driftNodes = nodesWithDrift(input.violations);
    const driftEdges = edgeIdsWithDrift(input.violations);
    const strokeHairline = Math.max(0.6 / zoom, 0.05);
    const strokeThick = Math.max(1.4 / zoom, 0.08);
    const radius = Math.max(8 / Math.max(zoom, 0.6), 2);

    for (const { node, ghost, dimmed } of renderedNodes) {
      const rect = nodeRect(node);
      const selected = node.id === input.selectedId;
      const hovered = node.id === input.hoverId;
      const traced = input.trace?.visited.has(node.id) ?? false;
      const drift = driftNodes.has(node.id);
      const alpha = dimmed ? 0.25 : 1;
      let stroke = statusColor(node.status, theme);
      if (drift) stroke = theme.danger;
      if (ghost) stroke = withAlpha(theme.ink, 0.55);
      if (traced) stroke = theme.ink;
      let fill = ghost ? withAlpha(theme.background, 0.35) : theme.boxFill;
      if (traced) fill = [theme.highlight[0], theme.highlight[1], theme.highlight[2], 0.18];
      if (input.mode === "overlay" && node.graph_kind === "live") {
        fill = theme.name === "dark" ? [0.07, 0.14, 0.16, 0.96] : [1, 1, 1, 0.98];
      }
      if (selected) {
        pushBox(
          boxData,
          [rect.x - 3 / zoom, rect.y - 3 / zoom, rect.w + 6 / zoom, rect.h + 6 / zoom],
          withAlpha(theme.highlight, 0.35),
          withAlpha(theme.selection, 0.95),
          [radius + 2, strokeThick, 0, 0],
        );
      }
      pushBox(
        boxData,
        [rect.x, rect.y, rect.w, rect.h],
        withAlpha(fill, alpha),
        withAlpha(stroke, alpha),
        [
          radius,
          selected || hovered ? strokeThick : strokeHairline,
          ghost ? 7 / zoom : 0,
          ghost ? 1 : 0,
        ],
      );
      if (node.zoom_level === 0) {
        // Thin header band inside a system box.
        pushBox(
          boxData,
          [rect.x + 1 / zoom, rect.y + 1 / zoom, rect.w - 2 / zoom, 24],
          withAlpha(theme.ink, alpha * 0.05),
          [0, 0, 0, 0],
          [radius * 0.6, 0, 0, 5],
        );
      }

      let contentX = rect.x + 14;
      const contentY = rect.y + (node.zoom_level === 0 ? 34 : 24);
      const iconKey = node.icon_library && node.icon_name ? `${node.icon_library}:${node.icon_name}` : null;
      if (iconKey) {
        const icon = input.icons?.get(iconKey);
        const cache = input.iconCache ?? this.defaultIconCache;
        const cached = cache.peek(node.icon_library!, node.icon_name!);
        if (cached?.ready) {
          const size = 40;
          const sprite = packRect(packer, size, size);
          if (sprite) {
            packer.ctx.drawImage(cached.canvas as CanvasImageSource, sprite.x, sprite.y, size, size);
            const worldSize = Math.min(30, rect.h * 0.28);
            this.atlasQuad(
              atlasData,
              packer,
              sprite,
              [rect.x + 12, contentY, worldSize, worldSize],
              withAlpha(theme.ink, alpha),
              cached.palette,
            );
            contentX = rect.x + 16 + worldSize;
          }
        } else if (icon) {
          cache.request(icon, input.onIconReady);
        }
      }

      const titleSize = node.zoom_level === 0 ? 26 : node.zoom_level === 1 ? 22 : node.zoom_level === 2 ? 20 : 18;
      const maxWidth = Math.max(120, (rect.w - (contentX - rect.x) - 16) * 2.2);
      addText(node.label, contentX, contentY, {
        size: titleSize,
        maxWidth,
        tint: withAlpha(theme.text, alpha),
        weight: 600,
      });
      let sub = "";
      if (node.zoom_level === 2 && node.path) sub = node.path;
      else if (node.zoom_level === 0) sub = `${node.mapped_state === "unmapped" ? "Unmapped" : node.lane ?? "system"}${node.agent_id ? " · agent active" : ""}`;
      else if (node.zoom_level === 3) sub = node.contract_kind ?? "contract";
      if (sub) {
        addText(sub, contentX, contentY + titleSize * 0.62, {
          size: 15,
          maxWidth,
          tint: withAlpha(theme.textMuted, alpha),
        });
      }
      if (node.mapped_state === "unmapped" && node.zoom_level === 2) {
        pushBox(
          boxData,
          [rect.x + rect.w - 26, rect.y + 8, 18, 18],
          withAlpha(theme.inReview, alpha),
          [0, 0, 0, 0],
          [9, 0, 0, 2],
        );
      }
      if (node.agent_id) {
        pushBox(
          boxData,
          [rect.x + rect.w - 22, rect.y + 8, 14, 14],
          withAlpha(theme.claimed, alpha),
          [0, 0, 0, 0],
          [7, 0, 0, 2],
        );
      }
      // Hover/connect ports: small dots on the four sides of the hovered box.
      if (hovered || selected) {
        const portSize = 8 / zoom;
        const points: Array<[number, number]> = [
          [rect.x + rect.w / 2, rect.y],
          [rect.x + rect.w / 2, rect.y + rect.h],
          [rect.x, rect.y + rect.h / 2],
          [rect.x + rect.w, rect.y + rect.h / 2],
        ];
        for (const [px, py] of points) {
          pushBox(
            boxData,
            [px - portSize / 2, py - portSize / 2, portSize, portSize],
            theme.selection,
            theme.ink,
            [portSize / 2, 0, 0, 2],
          );
        }
      }
    }

    // Wires: 90-degree curved bends only, drawn as instanced GPU primitives.
    const sourceZoomById = new Map(input.nodes.map((node) => [node.id, node.zoom_level]));
    for (const routed of input.routed) {
      const edge = input.edges.find((candidate) => candidate.id === routed.id);
      if (!edge) continue;
      if (!visibleNodeIds.has(edge.source_id) || !visibleNodeIds.has(edge.target_id)) continue;
      const sourceZoom = sourceZoomById.get(edge.source_id) ?? 0;
      const targetZoom = sourceZoomById.get(edge.target_id) ?? 0;
      const highlighted =
        Boolean(input.trace?.edges.has(edge.id)) ||
        edge.source_id === input.selectedId ||
        edge.target_id === input.selectedId ||
        edge.source_id === input.hoverId ||
        edge.target_id === input.hoverId ||
        edge.source_id === input.selectedId;
      const drift = edge.drift_status === "forbidden" || driftEdges.has(edge.id);
      if (
        input.mode !== "overlay" &&
        !isEdgeVisibleAtZoom({ zoom, sourceZoom, targetZoom, highlighted, drift })
      ) {
        continue;
      }
      const ghost = input.mode === "overlay" && edge.graph_kind === "blueprint";
      let color: [number, number, number, number] = withAlpha(theme.ink, ghost ? 0.45 : 0.72);
      let width = (highlighted ? 1.6 : 1.15) / zoom;
      width = Math.min(4, Math.max(width, 0.08));
      let dash = ghost ? 9 / zoom : 0;
      if (drift) {
        color = theme.danger;
        width = Math.max(width, 1.7 / zoom);
        dash = 0;
      }
      if (highlighted && !drift) {
        color = ghost ? withAlpha(theme.ink, 0.55) : theme.ink;
      }
      if (traceActive && !input.trace!.edges.has(edge.id)) {
        color = withAlpha(color, 0.2);
        width = 1 / zoom;
      }
      let primitives: WirePrimitive[];
      try {
        primitives = buildWireGeometry(routed.points, {
          radius: ghost ? 6 : 10,
          arrowStart: edge.direction === "bi",
        });
      } catch {
        continue;
      }
      for (const primitive of primitives) {
        pushWirePrimitive(wireData, primitive, color, width, dash, zoom);
      }
      if (edge.label && (zoom >= 0.35 && (highlighted || drift || zoomLevelFor(zoom) <= 1))) {
        const midIndex = Math.floor(routed.points.length / 2);
        const a = routed.points[Math.max(0, midIndex - 1)];
        const b = routed.points[Math.min(routed.points.length - 1, midIndex)];
        const midX = (a.x + b.x) / 2;
        const midY = (a.y + b.y) / 2 - 12 / zoom;
        const label = edge.label;
        const raster = rasterizeText(label, {
          fontSize: 16,
          color: "#ffffff",
          padding: 4,
          maxWidth: 180,
        });
        const sprite = packRect(packer, raster.width, raster.height);
        if (sprite) {
          packer.ctx.save();
          packer.ctx.font = '500 16px "Inter", "Segoe UI", system-ui, sans-serif';
          packer.ctx.textBaseline = "middle";
          packer.ctx.fillStyle = "#ffffff";
          packer.ctx.fillText(label, sprite.x + 4, sprite.y + sprite.h / 2, 180);
          packer.ctx.restore();
          const worldH = 14 / Math.max(zoom, 0.4);
          const worldW = worldH * (sprite.w / Math.max(1, sprite.h));
          this.atlasQuad(
            atlasData,
            packer,
            sprite,
            [midX - worldW / 2, midY - worldH / 2, worldW, worldH],
            withAlpha(theme.textMuted, 0.95),
            false,
          );
        }
      }
    }

    if (input.marquee) {
      const { x, y, w, h } = input.marquee;
      pushBox(
        boxData,
        [x, y, w, h],
        withAlpha(theme.highlight, 0.16),
        theme.selection,
        [0, Math.max(1 / zoom, 0.08), 0, 4],
      );
    }
    if (input.connecting) {
      const { from, to } = input.connecting;
      const midX = (from.x + to.x) / 2;
      const points = [
        from,
        { x: midX, y: from.y },
        { x: midX, y: to.y },
        to,
      ];
      for (const primitive of buildWireGeometry(points)) {
        pushWirePrimitive(
          wireData,
          primitive,
          withAlpha(theme.selection, 0.9),
          Math.max(1.2 / zoom, 0.08),
          0,
          zoom,
        );
      }
    }

    const boxArray = new Float32Array(boxData);
    const wireArray = new Float32Array(wireData);
    const atlasArray = new Float32Array(atlasData);
    this.boxes.draw(boxArray, cameraUniform, viewport);
    this.wires.draw(wireArray, cameraUniform, viewport);
    if (atlasArray.length > 0) {
      this.atlasProgram.uploadAtlas(packer.canvas);
      this.atlasProgram.draw(atlasArray, cameraUniform, viewport);
    }
    void dpr;
    void BOX_STRIDE_FLOATS;
    void WIRE_STRIDE_FLOATS;
    void ATLAS_STRIDE_FLOATS;
  }

  dispose(): void {
    this.disposed = true;
    this.canvas.removeEventListener("webglcontextlost", this.onLost);
    this.canvas.removeEventListener("webglcontextrestored", this.onRestored);
    this.grid?.dispose();
    this.boxes?.dispose();
    this.wires?.dispose();
    this.atlasProgram?.dispose();
    this.grid = null;
    this.boxes = null;
    this.wires = null;
    this.atlasProgram = null;
    this.gl = null;
    this.packer = null;
    this.defaultIconCache.clear();
    this.textCache.clear();
  }
}

export function resolveTheme(name: "light" | "dark"): ThemeTokens {
  return name === "dark" ? DARK_BLUEPRINT_THEME : LIGHT_THEME;
}
