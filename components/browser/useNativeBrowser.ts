"use client";

import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  isRectOccludedByOverlay,
  OVERLAY_SELECTOR,
  type BrowserBounds,
  type DevicePreset,
} from "./browserUtils";

interface NativeBrowserLoadEvent {
  url: string;
  loading: boolean;
}

const subscribeNoop = () => () => {};

function isDesktopTauri(): boolean {
  return typeof window !== "undefined" && isTauri();
}

function readVisibleBounds(element: HTMLElement): BrowserBounds | null {
  const hostRect = element.getBoundingClientRect();
  let left = Math.max(0, hostRect.left);
  let top = Math.max(0, hostRect.top);
  let right = Math.min(window.innerWidth, hostRect.right);
  let bottom = Math.min(window.innerHeight, hostRect.bottom);

  const stage = element.closest<HTMLElement>(".browser-stage") ?? element.parentElement;
  if (stage) {
    const stageRect = stage.getBoundingClientRect();
    left = Math.max(left, stageRect.left);
    top = Math.max(top, stageRect.top);
    right = Math.min(right, stageRect.right);
    bottom = Math.min(bottom, stageRect.bottom);
  }

  const pane = element.closest<HTMLElement>(".right-pane");
  if (pane) {
    const paneRect = pane.getBoundingClientRect();
    left = Math.max(left, paneRect.left);
    top = Math.max(top, paneRect.top);
    right = Math.min(right, paneRect.right);
    bottom = Math.min(bottom, paneRect.bottom);
  }

  const width = Math.round(right - left);
  const height = Math.round(bottom - top);
  if (width < 2 || height < 2) return null;

  return { x: Math.round(left), y: Math.round(top), width, height };
}

function nodeMayAffectOverlay(node: Node): boolean {
  if (!(node instanceof Element)) return false;
  return node.matches(OVERLAY_SELECTOR) || node.querySelector(OVERLAY_SELECTOR) !== null;
}

export interface UseNativeBrowserResult {
  native: boolean;
  loading: boolean;
  error: string | null;
}

/**
 * Manages Hierarchy's Engine 1 native child webview (`inapp-browser`) for human browsing:
 * attaches load listeners before opening, clamps bounds to the right-pane stage, and
 * hides the native HWND layer whenever any in-app dialog/menu/permission modal overlaps it.
 */
export function useNativeBrowser({
  hostRef,
  url,
  active,
  device,
  reloadKey,
  onUrlSync,
}: {
  hostRef: RefObject<HTMLDivElement | null>;
  url: string | null;
  active: boolean;
  device: DevicePreset;
  reloadKey: number;
  onUrlSync?: (nextUrl: string) => void;
}): UseNativeBrowserResult {
  const native = useSyncExternalStore(subscribeNoop, isDesktopTauri, () => false);

  const currentUrlRef = useRef(url);
  const onUrlSyncRef = useRef(onUrlSync);
  const loadedUrlRef = useRef<string | null>(null);
  const isOpenRef = useRef(false);
  const listenerReadyRef = useRef<Promise<void>>(Promise.resolve());
  const lastBoundsRef = useRef<BrowserBounds | null>(null);
  const lastVisibleRef = useRef<boolean>(false);
  const lastReloadRef = useRef<number>(reloadKey);

  const [loadState, setLoadState] = useState<{ url: string | null; loading: boolean }>({
    url,
    loading: Boolean(url),
  });
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    currentUrlRef.current = url;
    onUrlSyncRef.current = onUrlSync;
  }, [url, onUrlSync]);

  const loading = Boolean(url) && loadState.url === url ? loadState.loading : Boolean(url && active);

  const syncNativeLayout = useCallback(() => {
    const host = hostRef.current;
    if (!native || !host || !isOpenRef.current) return;

    if (!active || !currentUrlRef.current) {
      if (lastVisibleRef.current) {
        lastVisibleRef.current = false;
        void invoke("inapp_browser_set_visible", { visible: false }).catch(() => {});
      }
      return;
    }

    const bounds = readVisibleBounds(host);
    if (!bounds) {
      if (lastVisibleRef.current) {
        lastVisibleRef.current = false;
        void invoke("inapp_browser_set_visible", { visible: false }).catch(() => {});
      }
      return;
    }

    const prev = lastBoundsRef.current;
    if (
      !prev ||
      prev.x !== bounds.x ||
      prev.y !== bounds.y ||
      prev.width !== bounds.width ||
      prev.height !== bounds.height
    ) {
      lastBoundsRef.current = bounds;
      void invoke("inapp_browser_set_bounds", { ...bounds }).catch(() => {});
    }

    const shouldShow = !isRectOccludedByOverlay(bounds);
    if (shouldShow !== lastVisibleRef.current) {
      lastVisibleRef.current = shouldShow;
      void invoke("inapp_browser_set_visible", { visible: shouldShow }).catch(() => {});
    }
  }, [active, hostRef, native]);

  useEffect(() => {
    if (!native) return;
    let alive = true;
    let unlisten: UnlistenFn | undefined;

    const ready = listen<NativeBrowserLoadEvent>("inapp-browser://load", (event) => {
      if (!alive) return;
      const payload = event.payload;
      const reportedUrl = payload.url || currentUrlRef.current;
      setLoadState({ url: reportedUrl, loading: payload.loading });
      if (payload.url) {
        loadedUrlRef.current = payload.url;
        if (payload.url !== currentUrlRef.current) {
          onUrlSyncRef.current?.(payload.url);
        }
      }
    })
      .then((stop) => {
        if (!alive) stop();
        else unlisten = stop;
      })
      .catch(() => {});

    listenerReadyRef.current = ready;
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [native]);

  useEffect(() => {
    if (!native) return;
    if (!active || !url) {
      if (isOpenRef.current) {
        lastVisibleRef.current = false;
        void invoke("inapp_browser_set_visible", { visible: false }).catch(() => {});
      }
      return;
    }

    const host = hostRef.current;
    if (!host) return;

    if (isOpenRef.current && loadedUrlRef.current === url) {
      syncNativeLayout();
      return;
    }

    let cancelled = false;
    const visibleBounds = readVisibleBounds(host);
    const bounds = visibleBounds ?? { x: 0, y: 0, width: 1, height: 1 };
    const shouldShow = visibleBounds !== null && !isRectOccludedByOverlay(visibleBounds);
    lastBoundsRef.current = bounds;
    lastVisibleRef.current = shouldShow;

    void listenerReadyRef.current
      .then(() => {
        if (cancelled) return;
        return invoke("inapp_browser_open", { url, ...bounds, visible: shouldShow });
      })
      .then(() => {
        if (cancelled) return;
        isOpenRef.current = true;
        loadedUrlRef.current = url;
        setError(null);
      })
      .catch((err) => {
        if (cancelled) return;
        setError(err instanceof Error ? err.message : String(err));
        setLoadState({ url, loading: false });
      });

    return () => {
      cancelled = true;
    };
  }, [active, hostRef, native, syncNativeLayout, url]);

  useEffect(() => {
    if (!native || !active || !url) return;
    if (reloadKey === lastReloadRef.current) return;
    lastReloadRef.current = reloadKey;
    void invoke("inapp_browser_reload").catch(() => {});
  }, [active, native, reloadKey, url]);

  useEffect(() => {
    if (!native) return;
    const host = hostRef.current;
    if (!host) return;

    let rafId = 0;
    const scheduleSync = () => {
      if (rafId) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => {
        rafId = 0;
        syncNativeLayout();
      });
    };

    const resizeObserver = new ResizeObserver(scheduleSync);
    resizeObserver.observe(host);
    const stage = host.closest<HTMLElement>(".browser-stage") ?? host.parentElement;
    if (stage) resizeObserver.observe(stage);

    const mutationObserver = new MutationObserver((records) => {
      for (const record of records) {
        for (const node of record.addedNodes) {
          if (nodeMayAffectOverlay(node)) {
            scheduleSync();
            return;
          }
        }
        for (const node of record.removedNodes) {
          if (nodeMayAffectOverlay(node)) {
            scheduleSync();
            return;
          }
        }
      }
    });
    mutationObserver.observe(document.body, { childList: true, subtree: true });

    window.addEventListener("resize", scheduleSync);
    stage?.addEventListener("scroll", scheduleSync, { passive: true });
    scheduleSync();

    return () => {
      if (rafId) cancelAnimationFrame(rafId);
      resizeObserver.disconnect();
      mutationObserver.disconnect();
      window.removeEventListener("resize", scheduleSync);
      stage?.removeEventListener("scroll", scheduleSync);
    };
  }, [device, hostRef, native, syncNativeLayout]);

  useEffect(() => {
    if (!native) return;
    return () => {
      isOpenRef.current = false;
      loadedUrlRef.current = null;
      void invoke("inapp_browser_close").catch(() => {});
    };
  }, [native]);

  return { native, loading, error };
}
