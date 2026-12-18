"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { HubError, hub as hubApi, type HubErrorShape } from "../client";
import { subscribe, type HubEvent } from "../events";
import {
  APP_THEME_SETTING_KEY,
  applyTheme,
  parseTheme,
  type AppTheme,
} from "../../theme";

/** True inside the Tauri webview; false in a normal browser tab. */
export function detectTauri(): boolean {
  if (typeof window === "undefined") return false;
  const w = window as unknown as Record<string, unknown>;
  return "__TAURI_INTERNALS__" in w || "__TAURI__" in w;
}

function prefixOf(key: string): string {
  const index = key.indexOf(":");
  return index === -1 ? key : key.slice(0, index);
}

/**
 * Which query prefixes an event makes stale. Unknown events invalidate
 * everything so new Hub features never leave stale UI behind.
 */
export function eventInvalidationPrefixes(kind: string): string[] | "*" {
  if (kind.startsWith("workspace.")) return ["workspaces"];
  if (kind.startsWith("project."))
    return ["projects", "tasks", "escalations", "reviewQueue", "audit", "plan", "reviewRequests"];
  if (kind.startsWith("plan.") || kind.startsWith("stage.") || kind.startsWith("phase."))
    return ["plans", "plan", "tasks", "stages", "audit"];
  if (kind === "setting.changed") return ["settings", "reviewPolicy", "hooks", "policies", "audit"];
  if (kind.startsWith("agent.")) return ["agents", "tasks", "settings"];
  if (kind.startsWith("evidence."))
    return [
      "evidence",
      "validationRuns",
      "hookRuns",
      "artifacts",
      "tasks",
      "reviewQueue",
      "audit",
      "vault",
    ];
  if (kind.startsWith("hook.")) return ["hooks", "hookRuns", "audit", "tasks", "reviewQueue"];
  if (kind.startsWith("review."))
    return ["reviewRequests", "reviewQueue", "reviewPolicy", "tasks", "audit"];
  if (kind.startsWith("escalation.")) return ["escalations", "tasks", "reviewQueue", "audit"];
  if (kind.startsWith("task."))
    return [
      "tasks",
      "task",
      "history",
      "lease",
      "evidence",
      "validationRuns",
      "hookRuns",
      "artifacts",
      "reviewQueue",
      "escalations",
      "audit",
      "taskGuidance",
    ];
  if (kind.startsWith("vault.")) return ["vault", "artifacts"];
  if (kind.startsWith("budget.")) return ["budgets", "costMeters", "projects"];
  if (kind.startsWith("mcp.")) return ["mcp"];
  if (kind.startsWith("provider."))
    return ["providers", "providerCliHints", "tierRoutes", "priceTable", "audit", "settings"];
  if (kind.startsWith("chat."))
    return ["conversations", "conversationMessages", "audit"];
  if (kind.startsWith("memory.")) return ["memory", "audit"];
  if (kind.startsWith("terminal.")) return [];
  if (kind.startsWith("git."))
    return ["gitRepoStatus", "gitRepoBranches", "gitRepoFileDiff", "audit"];
  if (kind.startsWith("graph.")) return ["canvas", "projects", "plan", "audit"];
  return "*";
}

export type QueryEntry<T = unknown> = {
  data: T | undefined;
  error: HubError | null;
  loading: boolean;
  stale: boolean;
};

export type HubContextValue = {
  available: boolean;
  queries: Record<string, QueryEntry>;
  loadQuery: (key: string, fetcher: () => Promise<unknown>) => Promise<void>;
  invalidate: (prefixes: string[] | "*") => void;
  refreshAll: () => void;
  lastSeq: number | null;
  prefsLoaded: boolean;
  activeWorkspaceId: string | null;
  activeProjectId: string | null;
  setActiveWorkspaceId: (id: string | null) => void;
  setActiveProjectId: (id: string | null) => void;
  theme: AppTheme;
  setTheme: (theme: AppTheme) => Promise<void>;
};

const HubContext = createContext<HubContextValue | null>(null);

const KEY_ACTIVE_WORKSPACE = "ui.active_workspace_id";
const KEY_ACTIVE_PROJECT = "ui.active_project_id";

const noopSubscribe = () => () => {};

function useTauriAvailability(override: boolean | undefined): boolean {
  return useSyncExternalStore(
    noopSubscribe,
    () => override ?? detectTauri(),
    () => override ?? false,
  );
}

export function HubProvider({
  children,
  available,
}: {
  children: ReactNode;
  available?: boolean;
}) {
  const isAvailable = useTauriAvailability(available);
  const [queries, setQueries] = useState<Record<string, QueryEntry>>({});
  const [lastSeqState, setLastSeqState] = useState<number | null>(null);
  const [activeWorkspaceId, setActiveWorkspaceState] = useState<string | null>(null);
  const [activeProjectId, setActiveProjectState] = useState<string | null>(null);
  const [theme, setThemeState] = useState<AppTheme>("light");
  const [prefsReady, setPrefsReady] = useState(false);

  const mountedRef = useRef(true);
  const queriesRef = useRef(queries);
  const inFlightRef = useRef(new Set<string>());
  const lastSeqRef = useRef<number | null>(null);
  const themeRef = useRef<AppTheme>("light");
  const themeTouchedRef = useRef(false);

  useEffect(() => {
    queriesRef.current = queries;
  }, [queries]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  // Active workspace/project and theme persist as computer-scope Hub settings.
  useEffect(() => {
    if (!isAvailable) return;
    let cancelled = false;
    Promise.all([
      hubApi.settingsGet("computer", null, KEY_ACTIVE_WORKSPACE),
      hubApi.settingsGet("computer", null, KEY_ACTIVE_PROJECT),
      hubApi.settingsGet("computer", null, APP_THEME_SETTING_KEY),
    ])
      .then(([workspace, project, savedTheme]) => {
        if (cancelled) return;
        if (typeof workspace === "string") setActiveWorkspaceState(workspace);
        if (typeof project === "string") setActiveProjectState(project);
        const parsedTheme = parseTheme(savedTheme);
        if (parsedTheme && !themeTouchedRef.current) {
          themeRef.current = parsedTheme;
          setThemeState(parsedTheme);
        }
      })
      .catch(() => {
        // Missing settings are fine; selection falls back to the first item.
      })
      .finally(() => {
        if (!cancelled) setPrefsReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, [isAvailable]);

  const persistSetting = useCallback(
    (key: string, value: string | null) => {
      if (!isAvailable) return;
      void hubApi.settingsSet("computer", null, key, value).catch(() => {
        // Selection still works for this session if persisting fails.
      });
    },
    [isAvailable],
  );

  const loadQuery = useCallback(async (key: string, fetcher: () => Promise<unknown>) => {
    if (inFlightRef.current.has(key)) return;
    inFlightRef.current.add(key);
    setQueries((prev) => ({
      ...prev,
      [key]: {
        data: prev[key]?.data,
        error: prev[key]?.error ?? null,
        loading: true,
        stale: false,
      },
    }));
    try {
      const data = await fetcher();
      if (!mountedRef.current) return;
      setQueries((prev) => ({
        ...prev,
        [key]: { data, error: null, loading: false, stale: false },
      }));
    } catch (error) {
      if (!mountedRef.current) return;
      setQueries((prev) => ({
        ...prev,
        [key]: {
          data: prev[key]?.data,
          error: HubError.from(error),
          loading: false,
          stale: false,
        },
      }));
    } finally {
      inFlightRef.current.delete(key);
    }
  }, []);

  const invalidate = useCallback((prefixes: string[] | "*") => {
    setQueries((prev) => {
      const next: Record<string, QueryEntry> = {};
      for (const [key, entry] of Object.entries(prev)) {
        const hit = prefixes === "*" || prefixes.includes(prefixOf(key));
        next[key] = hit ? { ...entry, stale: true } : entry;
      }
      return next;
    });
  }, []);

  const refreshAll = useCallback(() => {
    setQueries((prev) => {
      const next: Record<string, QueryEntry> = {};
      for (const [key, entry] of Object.entries(prev)) {
        next[key] = { ...entry, stale: true };
      }
      return next;
    });
  }, []);

  // Subscribe once to the single hub://event channel.
  useEffect(() => {
    if (!isAvailable) return;
    let cancelled = false;
    let unlisten: (() => void) | null = null;

    subscribe(null, (event: HubEvent) => {
      const last = lastSeqRef.current;
      if (last !== null && event.seq <= last) return;
      const gap = last !== null && event.seq > last + 1;
      lastSeqRef.current = event.seq;
      setLastSeqState(event.seq);
      if (gap) {
        refreshAll();
        return;
      }
      invalidate(eventInvalidationPrefixes(event.kind));
    })
      .then((stop) => {
        if (cancelled) stop();
        else unlisten = stop;
      })
      .catch(() => {
        // Event channel is best-effort; polling refreshes still work.
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [isAvailable, invalidate, refreshAll]);

  const setActiveWorkspaceId = useCallback(
    (id: string | null) => {
      setActiveWorkspaceState(id);
      persistSetting(KEY_ACTIVE_WORKSPACE, id);
      setActiveProjectState(null);
      persistSetting(KEY_ACTIVE_PROJECT, null);
    },
    [persistSetting],
  );

  const setActiveProjectId = useCallback(
    (id: string | null) => {
      setActiveProjectState(id);
      persistSetting(KEY_ACTIVE_PROJECT, id);
    },
    [persistSetting],
  );

  const setTheme = useCallback(
    async (next: AppTheme) => {
      if (next === themeRef.current) return;
      const previous = themeRef.current;
      themeTouchedRef.current = true;
      themeRef.current = next;
      setThemeState(next);
      if (!isAvailable) return;
      try {
        await hubApi.settingsSet("computer", null, APP_THEME_SETTING_KEY, next);
      } catch (error) {
        themeRef.current = previous;
        setThemeState(previous);
        throw error;
      }
    },
    [isAvailable],
  );

  const value = useMemo<HubContextValue>(
    () => ({
      available: isAvailable,
      queries,
      loadQuery,
      invalidate,
      refreshAll,
      lastSeq: lastSeqState,
      prefsLoaded: !isAvailable || prefsReady,
      activeWorkspaceId,
      activeProjectId,
      setActiveWorkspaceId,
      setActiveProjectId,
      theme,
      setTheme,
    }),
    [
      isAvailable,
      queries,
      loadQuery,
      invalidate,
      refreshAll,
      lastSeqState,
      prefsReady,
      activeWorkspaceId,
      activeProjectId,
      setActiveWorkspaceId,
      setActiveProjectId,
      theme,
      setTheme,
    ],
  );

  return <HubContext.Provider value={value}>{children}</HubContext.Provider>;
}

export function useHub(): HubContextValue {
  const context = useContext(HubContext);
  if (!context) throw new Error("useHub must be used inside <HubProvider>.");
  return context;
}

export function useHubQuery<T>(
  key: string,
  fetcher: () => Promise<T>,
  options: { enabled?: boolean } = {},
): {
  data: T | undefined;
  error: HubError | null;
  loading: boolean;
  refresh: () => void;
} {
  const ctx = useHub();
  const enabled = (options.enabled ?? true) && ctx.available;
  const fetcherRef = useRef(fetcher);
  useEffect(() => {
    fetcherRef.current = fetcher;
  });
  const entry = ctx.queries[key];
  const shouldLoad = enabled && (!entry || entry.stale);
  const loadingRef = useRef(false);

  useEffect(() => {
    if (!enabled) return;
    const current = ctx.queries[key];
    if (!current || current.stale) {
      if (loadingRef.current) return;
      loadingRef.current = true;
      void ctx.loadQuery(key, () => fetcherRef.current()).finally(() => {
        loadingRef.current = false;
      });
    }
    // Deliberately keyed on the entry's stale flag plus key/enabled.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ctx, key, enabled, entry?.stale, entry === undefined]);

  const refresh = useCallback(() => {
    ctx.invalidate([prefixOf(key)]);
  }, [ctx, key]);

  return {
    data: entry?.data as T | undefined,
    error: entry?.error ?? null,
    loading: shouldLoad || (entry?.loading ?? false),
    refresh,
  };
}

export function useHubMutation<A extends unknown[], R>(
  action: (...args: A) => Promise<R>,
): {
  run: (...args: A) => Promise<R | undefined>;
  pending: boolean;
  error: HubError | null;
  reset: () => void;
} {
  const ctx = useHub();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<HubError | null>(null);
  const actionRef = useRef(action);
  useEffect(() => {
    actionRef.current = action;
  });
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const run = useCallback(
    async (...args: A): Promise<R | undefined> => {
      setPending(true);
      setError(null);
      try {
        const result = await actionRef.current(...args);
        if (mountedRef.current) {
          ctx.refreshAll();
        }
        return result;
      } catch (err) {
        if (mountedRef.current) setError(HubError.from(err));
        return undefined;
      } finally {
        if (mountedRef.current) setPending(false);
      }
    },
    [ctx],
  );

  const reset = useCallback(() => setError(null), []);

  return { run, pending, error, reset };
}

export function errorShape(error: unknown): HubErrorShape {
  const err = HubError.from(error);
  return {
    code: err.code,
    message: err.message,
    retryable: err.retryable,
    findings: err.findings,
  };
}
