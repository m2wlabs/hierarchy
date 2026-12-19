"use client";

import { useEffect, useRef, useState } from "react";
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type { AxElementRefDto } from "@/lib/hub/bindings/AxElementRefDto";
import type { ScreencastFrameDto } from "@/lib/hub/bindings/ScreencastFrameDto";
import { subscribe } from "@/lib/hub/events";

interface CdpCanvasViewportProps {
  sessionId: string;
  viewportWidth: number;
  viewportHeight: number;
  interactive: boolean;
  showSom: boolean;
  elements: AxElementRefDto[];
  onHumanInput: (event: Record<string, unknown>) => void;
}

/**
 * Live CDP `<canvas>` screencast renderer (B8/B10).
 *
 * Streams JPEG frames over Tauri v2 `Channel<ScreencastFrameDto>` with zero
 * native HWND z-order fighting: overlays (animated agent cursor, Set-of-Mark
 * badges, permission prompts, modals) composite cleanly at 60fps in React.
 */
export default function CdpCanvasViewport({
  sessionId,
  viewportWidth,
  viewportHeight,
  interactive,
  showSom,
  elements,
  onHumanInput,
}: CdpCanvasViewportProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [frameSize, setFrameSize] = useState<{ width: number; height: number }>({
    width: viewportWidth,
    height: viewportHeight,
  });
  const [hasFrame, setHasFrame] = useState(false);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [streamError, setStreamError] = useState<string | null>(null);

  // Subscribe to Tauri v2 Channel for live JPEG frames.
  useEffect(() => {
    if (typeof window === "undefined" || !isTauri()) return;
    let alive = true;
    const channel = new Channel<ScreencastFrameDto>();
    channel.onmessage = (frame) => {
      if (!alive || frame.session_id !== sessionId) return;
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;

      const img = new Image();
      img.onload = () => {
        if (!alive) return;
        const w = frame.width || img.naturalWidth || viewportWidth;
        const h = frame.height || img.naturalHeight || viewportHeight;
        if (canvas.width !== w || canvas.height !== h) {
          canvas.width = w;
          canvas.height = h;
          setFrameSize({ width: w, height: h });
        }
        ctx.drawImage(img, 0, 0, w, h);
        setHasFrame(true);
      };
      img.src = `data:${frame.mime || "image/jpeg"};base64,${frame.data_base64}`;
      if (frame.cursor_x !== null && frame.cursor_y !== null) {
        setCursor({ x: frame.cursor_x, y: frame.cursor_y });
      }
    };

    void invoke("browser_session_stream", {
      sessionId,
      onFrame: channel,
    })
      .then(() => {
        if (alive) setStreamError(null);
      })
      .catch((err) => {
        if (alive) setStreamError(err instanceof Error ? err.message : String(err));
      });

    return () => {
      alive = false;
    };
  }, [sessionId, viewportHeight, viewportWidth]);

  // Listen for live `browser.cursor_moved` Hub events for instant cursor animation.
  useEffect(() => {
    if (typeof window === "undefined" || !isTauri()) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    void subscribe("browser.cursor_moved", (event) => {
      if (!alive) return;
      const data = event.data as { sessionId?: string; x?: number; y?: number } | null;
      if (data?.sessionId === sessionId && typeof data.x === "number" && typeof data.y === "number") {
        setCursor({ x: data.x, y: data.y });
      }
    })
      .then((stop) => {
        if (!alive) stop();
        else unlisten = stop;
      })
      .catch(() => {});
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [sessionId]);

  const toViewportCoords = (clientX: number, clientY: number) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const x = ((clientX - rect.left) / rect.width) * frameSize.width;
    const y = ((clientY - rect.top) / rect.height) * frameSize.height;
    return {
      x: Math.max(0, Math.min(frameSize.width, Math.round(x))),
      y: Math.max(0, Math.min(frameSize.height, Math.round(y))),
    };
  };

  const buttonName = (btn: number) => (btn === 2 ? "right" : btn === 1 ? "middle" : "left");

  return (
    <div
      className="browser-cdp-wrap"
      tabIndex={0}
      aria-label="Live CDP browser viewport"
      onKeyDown={(ev) => {
        if (!interactive) return;
        ev.preventDefault();
        const modifiers =
          (ev.altKey ? 1 : 0) |
          (ev.ctrlKey ? 2 : 0) |
          (ev.metaKey ? 4 : 0) |
          (ev.shiftKey ? 8 : 0);
        onHumanInput({
          kind: "key_down",
          key: ev.key,
          text: ev.key.length === 1 ? ev.key : null,
          modifiers,
        });
      }}
      onKeyUp={(ev) => {
        if (!interactive) return;
        ev.preventDefault();
        const modifiers =
          (ev.altKey ? 1 : 0) |
          (ev.ctrlKey ? 2 : 0) |
          (ev.metaKey ? 4 : 0) |
          (ev.shiftKey ? 8 : 0);
        onHumanInput({ kind: "key_up", key: ev.key, modifiers });
      }}
    >
      <div style={{ position: "relative", maxWidth: "100%", maxHeight: "100%", display: "inline-flex" }}>
        <canvas
          ref={canvasRef}
          width={frameSize.width}
          height={frameSize.height}
          className={`browser-cdp-canvas${interactive ? " browser-cdp-canvas--interactive" : ""}`}
          onMouseDown={(ev) => {
            if (!interactive) return;
            const pt = toViewportCoords(ev.clientX, ev.clientY);
            if (!pt) return;
            onHumanInput({
              kind: "mouse_down",
              x: pt.x,
              y: pt.y,
              button: buttonName(ev.button),
              click_count: ev.detail || 1,
            });
          }}
          onMouseUp={(ev) => {
            if (!interactive) return;
            const pt = toViewportCoords(ev.clientX, ev.clientY);
            if (!pt) return;
            onHumanInput({
              kind: "mouse_up",
              x: pt.x,
              y: pt.y,
              button: buttonName(ev.button),
              click_count: ev.detail || 1,
            });
          }}
          onWheel={(ev) => {
            if (!interactive) return;
            const pt = toViewportCoords(ev.clientX, ev.clientY);
            if (!pt) return;
            onHumanInput({
              kind: "wheel",
              x: pt.x,
              y: pt.y,
              delta_x: ev.deltaX,
              delta_y: ev.deltaY,
            });
          }}
        />

        {/* React 60fps overlay: Set-of-Mark boxes & animated agent cursor */}
        <div className="browser-cdp-overlay" aria-hidden="true">
          {showSom &&
            elements.map((el) => {
              if (!el.bounds || el.sensitive || el.bounds.width < 4 || el.bounds.height < 4) {
                return null;
              }
              const leftPct = (el.bounds.x / Math.max(1, frameSize.width)) * 100;
              const topPct = (el.bounds.y / Math.max(1, frameSize.height)) * 100;
              const wPct = (el.bounds.width / Math.max(1, frameSize.width)) * 100;
              const hPct = (el.bounds.height / Math.max(1, frameSize.height)) * 100;
              return (
                <div
                  key={el.ref_id}
                  className="browser-som-box"
                  style={{
                    left: `${leftPct}%`,
                    top: `${topPct}%`,
                    width: `${wPct}%`,
                    height: `${hPct}%`,
                  }}
                >
                  <span className="browser-som-badge">{el.index}</span>
                </div>
              );
            })}

          {cursor && !interactive && (
            <div
              className="browser-agent-cursor"
              style={{
                left: `${(cursor.x / Math.max(1, frameSize.width)) * 100}%`,
                top: `${(cursor.y / Math.max(1, frameSize.height)) * 100}%`,
              }}
            />
          )}
        </div>
      </div>

      {!hasFrame && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            pointerEvents: "none",
            color: "var(--blueprint-muted)",
            fontFamily: "var(--font-mono)",
            fontSize: "var(--text-2xs)",
          }}
        >
          {streamError ? `Stream notice: ${streamError}` : "Waiting for CDP screencast frame…"}
        </div>
      )}
    </div>
  );
}
