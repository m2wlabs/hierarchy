"use client";

import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

const noopSubscribe = () => () => {};

function detectTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function detectWindows(): boolean {
  return typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
}

/**
 * Native Windows 11 caption buttons (minimize / maximize-restore / close) for
 * the undecorated main window. Sized to the standard Windows 11 caption button
 * geometry (46 x 32 CSS px) and rendered with the system Segoe Fluent Icons
 * glyphs on Windows, with rounded Fluent SVG fallbacks on other platforms.
 * Renders nothing outside the Tauri shell (plain browser dev).
 */
export default function WindowControls({ className = "" }: { className?: string }) {
  const inTauri = useSyncExternalStore(noopSubscribe, detectTauri, () => false);
  const isWindows = useSyncExternalStore(noopSubscribe, detectWindows, () => false);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!inTauri) return;
    const appWindow = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const sync = () => {
      appWindow
        .isMaximized()
        .then((value) => {
          if (!disposed) setMaximized(value);
        })
        .catch(() => {});
    };

    sync();
    appWindow
      .onResized(sync)
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [inTauri]);

  const minimize = useCallback(() => void getCurrentWindow().minimize(), []);
  const toggleMaximize = useCallback(() => void getCurrentWindow().toggleMaximize(), []);
  const close = useCallback(() => void getCurrentWindow().close(), []);

  if (!inTauri) return null;

  return (
    <div className={`window-controls${className ? ` ${className}` : ""}`}>
      <button
        type="button"
        className="window-controls__btn"
        aria-label="Minimize"
        title="Minimize"
        onClick={minimize}
      >
        {isWindows ? (
          <span aria-hidden="true" className="window-controls__glyph">
            {"\uE921"}
          </span>
        ) : (
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
            <line x1="1" y1="6" x2="11" y2="6" />
          </svg>
        )}
      </button>
      <button
        type="button"
        className="window-controls__btn"
        aria-label={maximized ? "Restore" : "Maximize"}
        title={maximized ? "Restore" : "Maximize"}
        onClick={toggleMaximize}
      >
        {isWindows ? (
          <span aria-hidden="true" className="window-controls__glyph">
            {maximized ? "\uE923" : "\uE922"}
          </span>
        ) : maximized ? (
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
            <rect x="1.5" y="3.5" width="7" height="7" rx="1.25" />
            <path d="M3.5 3.5V2.75A1.25 1.25 0 0 1 4.75 1.5h4.5A1.25 1.25 0 0 1 10.5 2.75v4.5A1.25 1.25 0 0 1 9.25 8.5H8.5" />
          </svg>
        ) : (
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
            <rect x="1.5" y="1.5" width="9" height="9" rx="1.5" />
          </svg>
        )}
      </button>
      <button
        type="button"
        className="window-controls__btn window-controls__btn--close"
        aria-label="Close"
        title="Close"
        onClick={close}
      >
        {isWindows ? (
          <span aria-hidden="true" className="window-controls__glyph">
            {"\uE8BB"}
          </span>
        ) : (
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
            <path d="M1.75 1.75L10.25 10.25M10.25 1.75L1.75 10.25" />
          </svg>
        )}
      </button>
    </div>
  );
}
