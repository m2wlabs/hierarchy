"use client";

import WindowControls from "./WindowControls";

/**
 * Drag handle + caption buttons for full-bleed pages that have no Titlebar
 * (e.g. /brand). Fixed to the top of the window, 32-pixel tall.
 */
export default function WindowDragStrip() {
  return (
    <div className="window-strip" data-tauri-drag-region>
      <WindowControls />
    </div>
  );
}
