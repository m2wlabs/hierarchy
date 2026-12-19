/** Pure helpers for Hierarchy's In-App Browser (URL normalization, history, presets, occlusion). */

export type DevicePreset = "desktop" | "tablet" | "mobile";

export interface BrowserBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface RecentVisit {
  url: string;
  label: string;
  visitedAt: number;
}

export interface BrowserHistoryState {
  entries: string[];
  /** `-1` means the standby/landing view; `>= 0` points to the active entry. */
  index: number;
}

export const EMPTY_BROWSER_HISTORY: BrowserHistoryState = { entries: [], index: -1 };

export const DEVICE_PRESETS: readonly {
  id: DevicePreset;
  label: string;
  shortLabel: string;
  width: number;
  height: number;
}[] = [
  { id: "desktop", label: "Desktop (1280×800)", shortLabel: "1280", width: 1280, height: 800 },
  { id: "tablet", label: "Tablet (768×1024)", shortLabel: "768", width: 768, height: 1024 },
  { id: "mobile", label: "Mobile (390×844)", shortLabel: "390", width: 390, height: 844 },
];

export const RECENT_STORAGE_KEY = "hierarchy.browser.recent.v1";
const MAX_RECENTS = 8;

const ALLOWED_PROTOCOLS = new Set(["http:", "https:"]);
const LOCAL_HOST_PATTERN = /^(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\])(:\d+)?(\/|$)/i;
const HOST_PORT_PATTERN = /^[a-zA-Z0-9.-]+:\d+(\/|$)/;

/**
 * Normalizes a user-typed address into a safe http(s) URL, or returns `null` when empty or
 * using a disallowed scheme (`javascript:`, `data:`, `file:`, `chrome:`, etc.).
 */
export function normalizeBrowserUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  const isLocalHost = LOCAL_HOST_PATTERN.test(trimmed);
  const isBareHostPort = HOST_PORT_PATTERN.test(trimmed);
  const hasScheme = !isLocalHost && !isBareHostPort && /^[a-zA-Z][a-zA-Z\d+\-.]*:/.test(trimmed);
  const candidate = hasScheme
    ? trimmed
    : isLocalHost
      ? `http://${trimmed}`
      : `https://${trimmed}`;

  try {
    const parsed = new URL(candidate);
    if (!ALLOWED_PROTOCOLS.has(parsed.protocol)) return null;
    if (!parsed.hostname) return null;
    return parsed.toString();
  } catch {
    return null;
  }
}

export function urlLabel(url: string): string {
  try {
    const parsed = new URL(url);
    const path = parsed.pathname === "/" ? "" : parsed.pathname.replace(/\/$/, "");
    return `${parsed.host}${path}`;
  } catch {
    return url;
  }
}

export function pushBrowserHistory(
  state: BrowserHistoryState,
  url: string,
): BrowserHistoryState {
  if (state.index >= 0 && state.entries[state.index] === url) return state;
  const sliced = state.entries.slice(0, state.index + 1);
  return { entries: [...sliced, url], index: sliced.length };
}

export function stepBrowserHistory(
  state: BrowserHistoryState,
  delta: -1 | 1,
): BrowserHistoryState {
  if (delta === -1) {
    if (state.index > 0) return { ...state, index: state.index - 1 };
    if (state.index === 0) return { ...state, index: -1 };
    return state;
  }
  if (state.index < state.entries.length - 1) {
    return { ...state, index: state.index + 1 };
  }
  return state;
}

export function recordRecentVisit(
  existing: readonly RecentVisit[],
  url: string,
  now = Date.now(),
): RecentVisit[] {
  const entry: RecentVisit = { url, label: urlLabel(url), visitedAt: now };
  return [entry, ...existing.filter((item) => item.url !== url)].slice(0, MAX_RECENTS);
}

export function parseRecentVisits(raw: unknown): RecentVisit[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter(
      (entry): entry is RecentVisit =>
        typeof entry === "object" &&
        entry !== null &&
        typeof entry.url === "string" &&
        normalizeBrowserUrl(entry.url) !== null &&
        typeof entry.label === "string" &&
        typeof entry.visitedAt === "number",
    )
    .slice(0, MAX_RECENTS);
}

export const OVERLAY_SELECTOR =
  '[role="menu"], [role="dialog"], [role="listbox"], .settings-modal, .chat-menu, .chat-hover-card, .browser-perm-overlay';

/** Whether any open popover, menu, or modal overlaps the given screen rectangle. */
export function isRectOccludedByOverlay(bounds: BrowserBounds): boolean {
  if (typeof document === "undefined") return false;
  const overlays = document.querySelectorAll<HTMLElement>(OVERLAY_SELECTOR);
  for (const overlay of overlays) {
    const r = overlay.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) continue;
    const overlaps =
      r.left < bounds.x + bounds.width &&
      r.right > bounds.x &&
      r.top < bounds.y + bounds.height &&
      r.bottom > bounds.y;
    if (overlaps) return true;
  }
  return false;
}

/** Parse comma- or whitespace-separated port list into sorted unique valid TCP ports. */
export function parseDevPortsInput(raw: string): number[] {
  const seen = new Set<number>();
  for (const part of raw.split(/[\s,;]+/)) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const num = Number(trimmed);
    if (Number.isInteger(num) && num >= 1 && num <= 65535) {
      seen.add(num);
    }
  }
  return Array.from(seen).sort((a, b) => a - b);
}
