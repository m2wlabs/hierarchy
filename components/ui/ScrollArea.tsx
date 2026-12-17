"use client";

import { useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import CScrollbar, { type CScrollbarHandle } from "./CScrollbar";

export default function ScrollArea({
  children,
  className,
  horizontal = false,
  vertical = true,
  regionRef: externalRegionRef,
  onScroll,
}: {
  children: ReactNode;
  className?: string;
  /** Mounts a horizontal bar under the vertical one. */
  horizontal?: boolean;
  /** Mounts the vertical bar and enables vertical overflow scrolling (default true). */
  vertical?: boolean;
  /** Optional ref attached to the underlying scrollable region element. */
  regionRef?: RefObject<HTMLDivElement | null>;
  /** Called as the scroll region moves. */
  onScroll?: (element: HTMLDivElement) => void;
}) {
  const internalRegionRef = useRef<HTMLDivElement>(null);
  const regionRef = externalRegionRef ?? internalRegionRef;
  const barRef = useRef<CScrollbarHandle>(null);
  const hBarRef = useRef<CScrollbarHandle>(null);

  const sync = (silent: boolean) => {
    const element = regionRef.current;
    if (!element) return;
    barRef.current?.update(
      element.scrollTop,
      Math.max(0, element.scrollHeight - element.clientHeight),
      element.clientHeight,
      silent,
    );
    hBarRef.current?.update(
      element.scrollLeft,
      Math.max(0, element.scrollWidth - element.clientWidth),
      element.clientWidth,
      silent,
    );
  };

  useLayoutEffect(() => {
    const element = regionRef.current;
    if (!element) return;

    const syncSilent = () => {
      barRef.current?.update(
        element.scrollTop,
        Math.max(0, element.scrollHeight - element.clientHeight),
        element.clientHeight,
        true,
      );
      hBarRef.current?.update(
        element.scrollLeft,
        Math.max(0, element.scrollWidth - element.clientWidth),
        element.clientWidth,
        true,
      );
    };
    syncSilent();
    const resize = new ResizeObserver(syncSilent);
    resize.observe(element);
    if (element.firstElementChild) resize.observe(element.firstElementChild);
    const mutations = new MutationObserver(syncSilent);
    mutations.observe(element, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["style"] });

    return () => {
      resize.disconnect();
      mutations.disconnect();
    };
  }, [horizontal, regionRef, vertical]);

  const handleScroll = () => {
    sync(false);
    if (regionRef.current) onScroll?.(regionRef.current);
  };

  return (
    <div
      className={`scroll-area${horizontal ? " scroll-area--horizontal" : ""}${horizontal && !vertical ? " scroll-area--x-only" : ""}${className ? ` ${className}` : ""}`}
    >
      <div ref={regionRef} className="scroll-area__region" onScroll={handleScroll} tabIndex={0}>
        {children}
      </div>
      {vertical && (
        <CScrollbar
          ref={barRef}
          orientation="vertical"
          onScroll={(position) => {
            const element = regionRef.current;
            if (element && element.scrollTop !== position) element.scrollTop = position;
          }}
        />
      )}
      {horizontal && (
        <CScrollbar
          ref={hBarRef}
          orientation="horizontal"
          onScroll={(position) => {
            const element = regionRef.current;
            if (element && element.scrollLeft !== position) element.scrollLeft = position;
          }}
        />
      )}
    </div>
  );
}
