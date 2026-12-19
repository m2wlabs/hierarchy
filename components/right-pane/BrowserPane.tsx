"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import CdpCanvasViewport from "@/components/browser/CdpCanvasViewport";
import DevToolsDrawer from "@/components/browser/DevToolsDrawer";
import PermissionPromptCard, {
  type PermissionDecisionValue,
} from "@/components/browser/PermissionPromptCard";
import {
  DEVICE_PRESETS,
  EMPTY_BROWSER_HISTORY,
  normalizeBrowserUrl,
  parseRecentVisits,
  pushBrowserHistory,
  RECENT_STORAGE_KEY,
  recordRecentVisit,
  stepBrowserHistory,
  urlLabel,
  type BrowserHistoryState,
  type DevicePreset,
  type RecentVisit,
} from "@/components/browser/browserUtils";
import { useNativeBrowser } from "@/components/browser/useNativeBrowser";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import StatusBadge from "@/components/ui/StatusBadge";
import Tag from "@/components/ui/Tag";
import type { BrowserDiagnosticsDto } from "@/lib/hub/bindings/BrowserDiagnosticsDto";
import type { BrowserHostFactsSummaryDto } from "@/lib/hub/bindings/BrowserHostFactsSummaryDto";
import type { BrowserKeyframeDto } from "@/lib/hub/bindings/BrowserKeyframeDto";
import type { BrowserPermissionRequestDto } from "@/lib/hub/bindings/BrowserPermissionRequestDto";
import type { BrowserRuleDto } from "@/lib/hub/bindings/BrowserRuleDto";
import type { BrowserRuntimeDto } from "@/lib/hub/bindings/BrowserRuntimeDto";
import type { BrowserSessionDto } from "@/lib/hub/bindings/BrowserSessionDto";
import type { BrowserSnapshotDto } from "@/lib/hub/bindings/BrowserSnapshotDto";
import { hub } from "@/lib/hub/client";
import { subscribe } from "@/lib/hub/events";
import { useHub } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

interface UserBrowserTab {
  id: string;
  history: BrowserHistoryState;
  device: DevicePreset;
  reloadKey: number;
}

function makeUserTab(id = "user-1"): UserBrowserTab {
  return {
    id,
    history: EMPTY_BROWSER_HISTORY,
    device: "desktop",
    reloadKey: 0,
  };
}

export default function BrowserPane() {
  const { available } = useHub();
  const { workspace, project } = useHubWorkspace();

  // Dual-engine tabs: user native webview tabs + live CDP agent/user sessions.
  const [userTabs, setUserTabs] = useState<UserBrowserTab[]>(() => [makeUserTab("user-1")]);
  const [sessions, setSessions] = useState<BrowserSessionDto[]>([]);
  const [activeTabId, setActiveTabId] = useState<string>("user-1");

  const [addressInput, setAddressInput] = useState("");
  const [drawerOpen, setDrawerOpen] = useState(true);
  const [showSom, setShowSom] = useState(false);

  // Live backend state
  const [runtimes, setRuntimes] = useState<BrowserRuntimeDto[]>([]);
  const [devPorts, setDevPorts] = useState<number[]>([]);
  const [rules, setRules] = useState<BrowserRuleDto[]>([]);
  const [pendingPermissions, setPendingPermissions] = useState<BrowserPermissionRequestDto[]>([]);
  const [diagnostics, setDiagnostics] = useState<BrowserDiagnosticsDto | null>(null);
  const [snapshot, setSnapshot] = useState<BrowserSnapshotDto | null>(null);
  const [hostFacts, setHostFacts] = useState<BrowserHostFactsSummaryDto | null>(null);
  const [keyframes, setKeyframes] = useState<BrowserKeyframeDto[]>([]);

  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; tone: "ok" | "error" } | null>(null);
  const [recents, setRecents] = useState<RecentVisit[]>(() => {
    if (typeof window === "undefined") return [];
    try {
      const raw = window.localStorage.getItem(RECENT_STORAGE_KEY);
      return raw ? parseRecentVisits(JSON.parse(raw)) : [];
    } catch {
      return [];
    }
  });

  const nativeHostRef = useRef<HTMLDivElement | null>(null);

  const activeUserTab = useMemo(
    () => userTabs.find((t) => t.id === activeTabId) ?? null,
    [activeTabId, userTabs],
  );
  const activeCdpSession = useMemo(
    () => sessions.find((s) => s.id === activeTabId && s.status !== "closed") ?? null,
    [activeTabId, sessions],
  );
  const workspaceId = workspace?.id;
  const projectId = project?.id;
  const activeCdpId = activeCdpSession?.id ?? null;
  const activeUserUrl =
    activeUserTab && activeUserTab.history.index >= 0
      ? activeUserTab.history.entries[activeUserTab.history.index] ?? null
      : null;

  const isNativeMode = Boolean(activeUserTab);
  const currentUrl = isNativeMode ? activeUserUrl : activeCdpSession?.current_url ?? null;

  // Keep address bar synchronized when switching tabs.
  const [lastSyncedUrlKey, setLastSyncedUrlKey] = useState("");
  const syncKey = `${activeTabId}|${currentUrl ?? ""}`;
  if (syncKey !== lastSyncedUrlKey) {
    setLastSyncedUrlKey(syncKey);
    setAddressInput(currentUrl && currentUrl !== "about:blank" ? currentUrl : "");
  }

  const recordRecent = useCallback((url: string) => {
    setRecents((prev) => {
      const next = recordRecentVisit(prev, url);
      try {
        window.localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(next));
      } catch {}
      return next;
    });
  }, []);

  // Native child webview lifecycle (Engine 1) — only visible when active user tab has a URL.
  const { loading: nativeLoading, error: nativeError } = useNativeBrowser({
    hostRef: nativeHostRef,
    url: activeUserUrl,
    active: isNativeMode && Boolean(activeUserUrl) && pendingPermissions.length === 0,
    device: activeUserTab?.device ?? "desktop",
    reloadKey: activeUserTab?.reloadKey ?? 0,
    onUrlSync: (nextUrl) => {
      if (!activeUserTab) return;
      setUserTabs((prev) =>
        prev.map((tab) =>
          tab.id === activeUserTab.id
            ? { ...tab, history: pushBrowserHistory(tab.history, nextUrl) }
            : tab,
        ),
      );
      setAddressInput(nextUrl);
      recordRecent(nextUrl);
    },
  });

  // Load runtimes, sessions, rules, pending permissions, and project dev ports.
  const refreshSessions = useCallback(async () => {
    if (!available) return;
    try {
      const list = await hub.browserSessionList(workspaceId);
      setSessions(list.filter((s) => s.status !== "closed"));
    } catch {}
  }, [available, workspaceId]);

  const refreshRules = useCallback(async () => {
    if (!available) return;
    try {
      setRules(await hub.browserRulesList());
    } catch {}
  }, [available]);

  const refreshPermissions = useCallback(async () => {
    if (!available) return;
    try {
      setPendingPermissions(await hub.browserPermissionPending());
    } catch {}
  }, [available]);

  const refreshDiagnostics = useCallback(
    async (clear = false) => {
      if (!available || !activeCdpId) return;
      try {
        const res = await hub.browserSessionDiagnostics(activeCdpId, { clear });
        setDiagnostics(res);
      } catch {}
    },
    [activeCdpId, available],
  );

  const refreshSnapshot = useCallback(async () => {
    if (!available || !activeCdpId) return;
    try {
      const res = await hub.browserSessionSnapshot(activeCdpId, {
        includeSomScreenshot: false,
      });
      setSnapshot(res);
    } catch (err) {
      setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
    }
  }, [activeCdpId, available]);

  const refreshHostFacts = useCallback(async () => {
    if (!available) return;
    try {
      const summary = await hub.browserHostFactsList({
        sessionId: activeCdpId ?? undefined,
      });
      setHostFacts(summary);
    } catch {}
  }, [activeCdpId, available]);

  const refreshKeyframes = useCallback(async () => {
    if (!available || !activeCdpId) return;
    try {
      setKeyframes(await hub.browserKeyframesList(activeCdpId));
    } catch {}
  }, [activeCdpId, available]);

  useEffect(() => {
    if (!available) return;
    let alive = true;
    void hub
      .browserRuntimeDetect()
      .then((list) => {
        if (alive) setRuntimes(list);
      })
      .catch(() => {});
    void hub
      .browserSessionList(workspaceId)
      .then((list) => {
        if (alive) setSessions(list.filter((s) => s.status !== "closed"));
      })
      .catch(() => {});
    void hub
      .browserRulesList()
      .then((list) => {
        if (alive) setRules(list);
      })
      .catch(() => {});
    void hub
      .browserPermissionPending()
      .then((list) => {
        if (alive) setPendingPermissions(list);
      })
      .catch(() => {});
    void hub
      .browserHostFactsList({})
      .then((summary) => {
        if (alive) setHostFacts(summary);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [available, workspaceId]);

  useEffect(() => {
    if (!available || !projectId) return;
    let alive = true;
    void hub
      .projectDevPortsGet(projectId)
      .then((ports) => {
        if (alive) setDevPorts(ports);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [available, projectId]);

  // Live Hub event subscription for browser.* events.
  useEffect(() => {
    if (!available) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    void subscribe(null, (event) => {
      if (!alive || !event.kind.startsWith("browser.")) return;
      if (
        event.kind === "browser.session_opened" ||
        event.kind === "browser.session_updated" ||
        event.kind === "browser.session_closed" ||
        event.kind === "browser.takeover_changed"
      ) {
        void refreshSessions();
        if (event.kind === "browser.session_opened") {
          const sid = (event.data as { sessionId?: string } | null)?.sessionId;
          if (sid) setActiveTabId(sid);
        }
      }
      if (
        event.kind === "browser.permission_required" ||
        event.kind === "browser.permission_resolved"
      ) {
        void refreshPermissions();
      }
      if (event.kind === "browser.host_facts_recorded") {
        void refreshHostFacts();
        void refreshDiagnostics(false);
        void refreshKeyframes();
      }
      if (event.kind === "browser.human_required") {
        const payload = event.data as { kind?: string; origin?: string } | null;
        setNotice({
          text: `Human action required (${payload?.kind ?? "check"}) on ${payload?.origin ?? "page"}. Click Take Over or Pop Out.`,
          tone: "error",
        });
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
  }, [
    available,
    refreshDiagnostics,
    refreshHostFacts,
    refreshKeyframes,
    refreshPermissions,
    refreshSessions,
  ]);

  // Auto-refresh diagnostics/facts when switching into a CDP session tab.
  useEffect(() => {
    if (!available || !activeCdpId) return;
    let alive = true;
    void hub
      .browserSessionDiagnostics(activeCdpId, {})
      .then((res) => {
        if (alive) setDiagnostics(res);
      })
      .catch(() => {});
    void hub
      .browserHostFactsList({ sessionId: activeCdpId })
      .then((summary) => {
        if (alive) setHostFacts(summary);
      })
      .catch(() => {});
    void hub
      .browserKeyframesList(activeCdpId)
      .then((frames) => {
        if (alive) setKeyframes(frames);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [activeCdpId, available]);

  const effectiveDevPorts = available && projectId ? devPorts : [];
  const effectiveDiagnostics = activeCdpId ? diagnostics : null;
  const effectiveSnapshot = activeCdpId ? snapshot : null;
  const effectiveKeyframes = activeCdpId ? keyframes : [];

  // ── User & CDP Navigation Handlers ────────────────────────────────────────

  const navigateActiveTab = async (raw: string) => {
    const normalized = normalizeBrowserUrl(raw);
    if (!normalized) {
      setNotice({
        text: "Enter a valid http:// or https:// URL (disallowed schemes are blocked).",
        tone: "error",
      });
      return;
    }
    setNotice(null);
    setAddressInput(normalized);
    recordRecent(normalized);

    if (activeUserTab) {
      setUserTabs((prev) =>
        prev.map((t) =>
          t.id === activeUserTab.id
            ? { ...t, history: pushBrowserHistory(t.history, normalized) }
            : t,
        ),
      );
      return;
    }

    if (activeCdpSession) {
      setBusyAction("navigate");
      try {
        await hub.browserSessionNavigate(activeCdpSession.id, normalized);
        await refreshSessions();
        await refreshDiagnostics(false);
        await refreshHostFacts();
        await refreshKeyframes();
      } catch (err) {
        setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
      } finally {
        setBusyAction(null);
      }
    }
  };

  const openNewCdpSession = async () => {
    if (!available) return;
    setBusyAction("open-cdp");
    setNotice(null);
    try {
      const created = await hub.browserSessionOpen({
        workspaceId: workspace?.id,
        projectId: project?.id,
        viewport: activeUserTab?.device ?? "desktop",
      });
      await refreshSessions();
      setActiveTabId(created.id);
      setNotice({
        text: `Isolated CDP session opened (${created.viewport_width}×${created.viewport_height}).`,
        tone: "ok",
      });
    } catch (err) {
      setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
    } finally {
      setBusyAction(null);
    }
  };

  const openNewUserTab = () => {
    const nextId = `user-${Date.now().toString(36)}`;
    setUserTabs((prev) => [...prev, makeUserTab(nextId)]);
    setActiveTabId(nextId);
  };

  const closeUserTab = (id: string) => {
    setUserTabs((prev) => {
      const remaining = prev.filter((t) => t.id !== id);
      const next = remaining.length > 0 ? remaining : [makeUserTab("user-1")];
      if (activeTabId === id) {
        setActiveTabId(next[0].id);
      }
      return next;
    });
  };

  const closeCdpSession = async (id: string) => {
    setBusyAction("close-cdp");
    try {
      await hub.browserSessionClose(id);
      await refreshSessions();
      if (activeTabId === id) {
        setActiveTabId(userTabs[0]?.id ?? "user-1");
      }
    } catch (err) {
      setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
    } finally {
      setBusyAction(null);
    }
  };

  const toggleTakeover = async () => {
    if (!activeCdpSession) return;
    setBusyAction("takeover");
    try {
      const next = !activeCdpSession.takeover_active;
      await hub.browserSessionTakeover(activeCdpSession.id, next);
      await refreshSessions();
      setNotice({
        text: next
          ? "Human Take Over active — click or type directly on the viewport."
          : "Take Over released — agent may resume.",
        tone: "ok",
      });
    } catch (err) {
      setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
    } finally {
      setBusyAction(null);
    }
  };

  const captureVaultScreenshot = async () => {
    if (!activeCdpSession) {
      setNotice({
        text: "Open a CDP session tab to capture masked Evidence Vault screenshots.",
        tone: "error",
      });
      return;
    }
    setBusyAction("screenshot");
    try {
      const receipt = await hub.browserSessionScreenshot(activeCdpSession.id, {
        includeSom: showSom,
        label: "manual-capture",
      });
      await refreshHostFacts();
      setNotice({
        text: `Masked screenshot saved to Evidence Vault (sha:${receipt.sha256.slice(0, 12)} · ${receipt.width}×${receipt.height}).`,
        tone: "ok",
      });
    } catch (err) {
      setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
    } finally {
      setBusyAction(null);
    }
  };

  const popoutCurrent = async () => {
    if (activeCdpSession) {
      try {
        await hub.browserSessionPopout(activeCdpSession.id);
      } catch (err) {
        setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
      }
      return;
    }
    if (currentUrl && typeof window !== "undefined") {
      window.open(currentUrl, "_blank", "noopener,noreferrer");
    }
  };

  const respondPermission = async (
    requestId: string,
    decision: PermissionDecisionValue,
    note?: string,
  ) => {
    setBusyAction("permission");
    try {
      await hub.browserPermissionRespond(requestId, decision, note);
      await refreshPermissions();
      await refreshRules();
    } catch (err) {
      setNotice({ text: err instanceof Error ? err.message : String(err), tone: "error" });
    } finally {
      setBusyAction(null);
    }
  };

  const activePermission = pendingPermissions[0] ?? null;
  const activeDevice: DevicePreset = activeUserTab?.device ?? "desktop";
  const deviceDef = DEVICE_PRESETS.find((d) => d.id === activeDevice) ?? DEVICE_PRESETS[0];

  const canGoBack = Boolean(activeUserTab && activeUserTab.history.index >= 0);
  const canGoForward = Boolean(
    activeUserTab && activeUserTab.history.index < activeUserTab.history.entries.length - 1,
  );

  return (
    <section className="right-pane right-pane--browser browser-pane" aria-label="Browser">
      {/* 1. Parallel Tab Strip: User Native Webviews + Live CDP Agent Sessions */}
      <div className="browser-tabs" role="tablist" aria-label="Browser tabs">
        <div className="browser-tabs__list">
          {userTabs.map((tab) => {
            const tabUrl = tab.history.index >= 0 ? tab.history.entries[tab.history.index] : null;
            const isActive = tab.id === activeTabId;
            return (
              <div
                key={tab.id}
                role="tab"
                tabIndex={0}
                aria-selected={isActive}
                className={`browser-tab${isActive ? " is-active" : ""}`}
                onClick={() => setActiveTabId(tab.id)}
                onKeyDown={(ev) => {
                  if (ev.key === "Enter" || ev.key === " ") setActiveTabId(tab.id);
                }}
              >
                <span className="browser-tab__dot" />
                <span className="browser-tab__label">
                  {tabUrl ? urlLabel(tabUrl) : "Browser"}
                </span>
                {userTabs.length > 1 && (
                  <button
                    type="button"
                    className="browser-tab__close"
                    aria-label="Close tab"
                    onClick={(ev) => {
                      ev.stopPropagation();
                      closeUserTab(tab.id);
                    }}
                  >
                    ×
                  </button>
                )}
              </div>
            );
          })}

          {sessions.map((session) => {
            const isActive = session.id === activeTabId;
            const dotClass = session.takeover_active
              ? "browser-tab__dot--takeover"
              : session.status === "waiting_permission" || session.status === "waiting_human"
                ? "browser-tab__dot--waiting"
                : "browser-tab__dot--cdp";
            return (
              <div
                key={session.id}
                role="tab"
                tabIndex={0}
                aria-selected={isActive}
                className={`browser-tab${isActive ? " is-active" : ""}`}
                onClick={() => setActiveTabId(session.id)}
                onKeyDown={(ev) => {
                  if (ev.key === "Enter" || ev.key === " ") setActiveTabId(session.id);
                }}
              >
                <span className={`browser-tab__dot ${dotClass}`} />
                <span className="browser-tab__label">
                  {session.current_url && session.current_url !== "about:blank"
                    ? `CDP · ${urlLabel(session.current_url)}`
                    : `CDP · ${session.agent_id ? "Agent" : "Session"}`}
                </span>
                <button
                  type="button"
                  className="browser-tab__close"
                  aria-label="Close CDP session"
                  onClick={(ev) => {
                    ev.stopPropagation();
                    void closeCdpSession(session.id);
                  }}
                >
                  ×
                </button>
              </div>
            );
          })}
        </div>

        <div className="browser-tabs__actions">
          <IconButton
            icon="plus"
            label="New user browser tab"
            size={22}
            iconSize={12}
            onClick={openNewUserTab}
          />
          <Button
            tone="secondary"
            size="compact"
            disabled={!available || busyAction === "open-cdp"}
            onClick={() => void openNewCdpSession()}
          >
            {busyAction === "open-cdp" ? "Starting…" : "+ CDP"}
          </Button>
        </div>
      </div>

      {/* 2. Address Bar + Navigation + Device Presets + Vault Capture */}
      <header className="browser-toolbar">
        <IconButton
          icon="arrow-left"
          label="Back"
          size={22}
          iconSize={13}
          disabled={!canGoBack}
          onClick={() => {
            if (!activeUserTab) return;
            setUserTabs((prev) =>
              prev.map((t) =>
                t.id === activeUserTab.id
                  ? { ...t, history: stepBrowserHistory(t.history, -1) }
                  : t,
              ),
            );
          }}
        />
        <IconButton
          icon="arrow-right"
          label="Forward"
          size={22}
          iconSize={13}
          disabled={!canGoForward}
          onClick={() => {
            if (!activeUserTab) return;
            setUserTabs((prev) =>
              prev.map((t) =>
                t.id === activeUserTab.id
                  ? { ...t, history: stepBrowserHistory(t.history, 1) }
                  : t,
              ),
            );
          }}
        />
        <IconButton
          icon="refresh"
          label="Reload"
          size={22}
          iconSize={13}
          disabled={!currentUrl}
          onClick={() => {
            if (activeUserTab) {
              setUserTabs((prev) =>
                prev.map((t) =>
                  t.id === activeUserTab.id ? { ...t, reloadKey: t.reloadKey + 1 } : t,
                ),
              );
            } else if (activeCdpSession && currentUrl) {
              void navigateActiveTab(currentUrl);
            }
          }}
        />

        <form
          className="browser-toolbar__form"
          onSubmit={(ev) => {
            ev.preventDefault();
            void navigateActiveTab(addressInput);
          }}
        >
          <input
            type="text"
            className="browser-toolbar__url"
            placeholder={
              effectiveDevPorts.length > 0
                ? `http://localhost:${effectiveDevPorts[0]}`
                : "http://localhost:3000 or https://docs.rs"
            }
            value={addressInput}
            onChange={(ev) => setAddressInput(ev.target.value)}
            aria-label="Browser address"
          />
        </form>

        <div className="browser-toolbar__presets" role="group" aria-label="Device preset">
          {DEVICE_PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              className={`browser-toolbar__preset${activeDevice === preset.id ? " is-active" : ""}`}
              title={preset.label}
              onClick={() => {
                if (!activeUserTab) return;
                setUserTabs((prev) =>
                  prev.map((t) =>
                    t.id === activeUserTab.id ? { ...t, device: preset.id } : t,
                  ),
                );
              }}
            >
              {preset.shortLabel}
            </button>
          ))}
        </div>

        <Tag tone={activeCdpSession ? "sun" : "neutral"}>
          {activeCdpSession ? "CDP" : "Native"}
        </Tag>

        <IconButton
          icon="camera"
          label="Capture masked screenshot to Evidence Vault"
          size={22}
          iconSize={13}
          disabled={!activeCdpSession || busyAction === "screenshot"}
          onClick={() => void captureVaultScreenshot()}
        />
        <IconButton
          icon="external-link"
          label="Pop out in native browser window"
          size={22}
          iconSize={13}
          disabled={!currentUrl && !activeCdpSession}
          onClick={() => void popoutCurrent()}
        />
        <IconButton
          icon="terminal-2"
          label={drawerOpen ? "Hide DevTools drawer" : "Show DevTools drawer"}
          size={22}
          iconSize={13}
          onClick={() => setDrawerOpen((v) => !v)}
        />
      </header>

      {/* 3. Live Agent Control / Human Takeover Strip */}
      {activeCdpSession && (
        <div
          className={`browser-agent-bar${activeCdpSession.takeover_active ? " browser-agent-bar--takeover" : activeCdpSession.status === "waiting_human" || activeCdpSession.status === "waiting_permission" ? " browser-agent-bar--blocked" : ""}`}
        >
          <div className="browser-agent-bar__copy">
            <StatusBadge
              status={
                activeCdpSession.takeover_active
                  ? "in-review"
                  : activeCdpSession.status === "waiting_human" ||
                      activeCdpSession.status === "waiting_permission"
                    ? "blocked"
                    : "approved"
              }
            >
              {activeCdpSession.takeover_active
                ? "Human Take Over"
                : activeCdpSession.status.replaceAll("_", " ")}
            </StatusBadge>
            <span className="browser-agent-bar__text">
              {activeCdpSession.takeover_active
                ? "Click or type on viewport · Agent paused"
                : activeCdpSession.agent_id
                  ? `Agent ${activeCdpSession.agent_id} controlling tab`
                  : "Isolated CDP browser session ready"}
            </span>
          </div>
          <div className="browser-agent-bar__actions">
            <Button
              tone={activeCdpSession.takeover_active ? "primary" : "secondary"}
              size="compact"
              disabled={busyAction === "takeover"}
              onClick={() => void toggleTakeover()}
            >
              {activeCdpSession.takeover_active ? "Release" : "Take Over"}
            </Button>
            <Button
              tone="danger"
              size="compact"
              disabled={busyAction === "close-cdp"}
              onClick={() => void closeCdpSession(activeCdpSession.id)}
            >
              Stop
            </Button>
          </div>
        </div>
      )}

      {/* Feedback Banner */}
      {(notice || nativeError) && (
        <div
          className={`browser-toast${notice?.tone === "error" || nativeError ? " browser-toast--error" : ""}`}
        >
          <span>{notice?.text ?? nativeError}</span>
          <IconButton
            icon="x"
            label="Dismiss notice"
            size={22}
            iconSize={11}
            onClick={() => setNotice(null)}
          />
        </div>
      )}

      {/* 4. Dual Viewport Stage (Engine 1 Native Webview OR Engine 2 Live CDP Canvas) */}
      <div className="browser-stage">
        {activeCdpSession ? (
          <CdpCanvasViewport
            sessionId={activeCdpSession.id}
            viewportWidth={activeCdpSession.viewport_width}
            viewportHeight={activeCdpSession.viewport_height}
            interactive={activeCdpSession.takeover_active || !activeCdpSession.agent_id}
            showSom={showSom}
            elements={effectiveSnapshot?.elements ?? []}
            onHumanInput={(event) => {
              void hub.browserSessionHumanInput(activeCdpSession.id, event).catch(() => {});
            }}
          />
        ) : activeUserUrl ? (
          <div
            ref={nativeHostRef}
            className="browser-native-host"
            style={{
              maxWidth: activeDevice === "desktop" ? "100%" : `${deviceDef.width}px`,
            }}
            aria-label={`Native webview showing ${activeUserUrl}`}
          >
            {nativeLoading && (
              <div
                style={{
                  position: "absolute",
                  top: 8,
                  right: 10,
                  fontFamily: "var(--font-mono)",
                  fontSize: "var(--text-3xs)",
                  color: "var(--ink-soft)",
                }}
              >
                Loading…
              </div>
            )}
          </div>
        ) : (
          <div className="browser-landing">
            <EmptyState
              icon="world"
              title="Hierarchy In-App Browser"
              text={
                runtimes.length > 0
                  ? `Dual-engine ready: Native WebView for human browsing + isolated CDP (${runtimes[0].name}) for agent testing, AX tree perception, and Evidence Vault screenshots.`
                  : "Enter a URL to browse in the isolated native webview, or open a CDP session once Chrome or Edge is available."
              }
              action={
                <div style={{ display: "flex", gap: 8, justifyContent: "center" }}>
                  <Button
                    tone="primary"
                    size="sm"
                    disabled={!available || busyAction === "open-cdp"}
                    onClick={() => void openNewCdpSession()}
                  >
                    Launch CDP Session
                  </Button>
                  <Button
                    tone="secondary"
                    size="sm"
                    onClick={() =>
                      void navigateActiveTab(
                        `http://localhost:${effectiveDevPorts[0] ?? 3000}`,
                      )
                    }
                  >
                    Preview localhost:{effectiveDevPorts[0] ?? 3000}
                  </Button>
                </div>
              }
            />

            {(effectiveDevPorts.length > 0 || recents.length > 0) && (
              <div className="browser-quick-chips">
                {effectiveDevPorts.map((port) => (
                  <button
                    key={`port-${port}`}
                    type="button"
                    className="browser-quick-chip"
                    onClick={() => void navigateActiveTab(`http://localhost:${port}`)}
                  >
                    localhost:{port}
                  </button>
                ))}
                {recents.map((item) => (
                  <button
                    key={item.url}
                    type="button"
                    className="browser-quick-chip"
                    onClick={() => void navigateActiveTab(item.url)}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            )}
          </div>
        )}

        {/* Interactive Permission Prompt Modal */}
        {activePermission && (
          <PermissionPromptCard
            request={activePermission}
            busy={busyAction === "permission"}
            onRespond={(reqId, decision, note) => void respondPermission(reqId, decision, note)}
          />
        )}
      </div>

      {/* 5. DevTools, Host Facts, Replay, Policy & Research Drawer */}
      {drawerOpen && (
        <DevToolsDrawer
          diagnostics={effectiveDiagnostics}
          snapshot={effectiveSnapshot}
          hostFacts={hostFacts}
          keyframes={effectiveKeyframes}
          rules={rules}
          runtimes={runtimes}
          devPorts={effectiveDevPorts}
          hasActiveCdp={Boolean(activeCdpSession)}
          showSom={showSom}
          onToggleSom={() => {
            const next = !showSom;
            setShowSom(next);
            if (next && !effectiveSnapshot) void refreshSnapshot();
          }}
          onRefreshDiagnostics={() => void refreshDiagnostics(false)}
          onClearDiagnostics={() => void refreshDiagnostics(true)}
          onRefreshSnapshot={() => void refreshSnapshot()}
          onRefreshHostFacts={() => void refreshHostFacts()}
          onRefreshKeyframes={() => void refreshKeyframes()}
          onUpsertRule={(input) => {
            const scopeRef =
              input.scope === "global"
                ? "global"
                : input.scope === "project"
                  ? project?.id ?? workspace?.id ?? "global"
                  : workspace?.id ?? "global";
            void hub
              .browserRulesUpsert({ ...input, scopeRef })
              .then(() => refreshRules())
              .catch((err) =>
                setNotice({
                  text: err instanceof Error ? err.message : String(err),
                  tone: "error",
                }),
              );
          }}
          onDeleteRule={(id) => {
            void hub
              .browserRulesDelete(id)
              .then(() => refreshRules())
              .catch(() => {});
          }}
          onSaveDevPorts={(ports) => {
            if (!project?.id) return;
            void hub
              .projectDevPortsSet(project.id, ports)
              .then((saved) => {
                setDevPorts(saved);
                setNotice({
                  text: `Saved project dev ports: ${saved.length ? saved.join(", ") : "none"}.`,
                  tone: "ok",
                });
              })
              .catch((err) =>
                setNotice({
                  text: err instanceof Error ? err.message : String(err),
                  tone: "error",
                }),
              );
          }}
          onWebSearch={(q) => hub.browserAiWebSearch(q)}
          onReadPage={(u) => hub.browserAiReadPage(u)}
          onImageSearch={(q) => hub.browserAiImageSearch(q)}
          onOpenUrl={(u) => void navigateActiveTab(u)}
          onClose={() => setDrawerOpen(false)}
        />
      )}

      {/* 6. Status Footer */}
      <footer className="browser-foot">
        <span>
          {activeCdpSession
            ? `Console: ${effectiveDiagnostics?.console_error_count ?? activeCdpSession.console_error_count} err · ${effectiveDiagnostics?.network.length ?? 0} req (${effectiveDiagnostics?.failed_request_count ?? activeCdpSession.failed_request_count} failed)`
            : `Native WebView · ${runtimes.length} CDP runtime(s) detected`}
        </span>
        <span>
          {effectiveDevPorts.length > 0 ? `Dev Ports: ${effectiveDevPorts.join(",")}` : "Dev Ports: none"} ·{" "}
          {sessions.length} live CDP
        </span>
      </footer>
    </section>
  );
}
