"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import ScrollArea from "@/components/ui/ScrollArea";
import StatusBadge from "@/components/ui/StatusBadge";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import type { BrowserDiagnosticsDto } from "@/lib/hub/bindings/BrowserDiagnosticsDto";
import type { BrowserHostFactsSummaryDto } from "@/lib/hub/bindings/BrowserHostFactsSummaryDto";
import type { BrowserKeyframeDto } from "@/lib/hub/bindings/BrowserKeyframeDto";
import type { BrowserRuleDto } from "@/lib/hub/bindings/BrowserRuleDto";
import type { BrowserRuntimeDto } from "@/lib/hub/bindings/BrowserRuntimeDto";
import type { BrowserSnapshotDto } from "@/lib/hub/bindings/BrowserSnapshotDto";
import type { ImageSearchResponseDto } from "@/lib/hub/bindings/ImageSearchResponseDto";
import type { ReadPageResponseDto } from "@/lib/hub/bindings/ReadPageResponseDto";
import type { WebSearchResponseDto } from "@/lib/hub/bindings/WebSearchResponseDto";
import { parseDevPortsInput } from "./browserUtils";

const DRAWER_TABS = [
  "Console",
  "Network",
  "AX Tree",
  "Host Facts",
  "Replay",
  "Policy",
  "Research",
];

export default function DevToolsDrawer({
  diagnostics,
  snapshot,
  hostFacts,
  keyframes,
  rules,
  runtimes,
  devPorts,
  hasActiveCdp,
  showSom,
  onToggleSom,
  onRefreshDiagnostics,
  onClearDiagnostics,
  onRefreshSnapshot,
  onRefreshHostFacts,
  onRefreshKeyframes,
  onUpsertRule,
  onDeleteRule,
  onSaveDevPorts,
  onWebSearch,
  onReadPage,
  onImageSearch,
  onOpenUrl,
  onClose,
}: {
  diagnostics: BrowserDiagnosticsDto | null;
  snapshot: BrowserSnapshotDto | null;
  hostFacts: BrowserHostFactsSummaryDto | null;
  keyframes: BrowserKeyframeDto[];
  rules: BrowserRuleDto[];
  runtimes: BrowserRuntimeDto[];
  devPorts: number[];
  hasActiveCdp: boolean;
  showSom: boolean;
  onToggleSom: () => void;
  onRefreshDiagnostics: () => void;
  onClearDiagnostics: () => void;
  onRefreshSnapshot: () => void;
  onRefreshHostFacts: () => void;
  onRefreshKeyframes: () => void;
  onUpsertRule: (input: {
    scope: "global" | "workspace" | "project";
    actionKind: "read_url" | "execute_url" | "download_url";
    originGlob: string;
    effect: "allow" | "ask" | "deny";
  }) => void;
  onDeleteRule: (id: string) => void;
  onSaveDevPorts: (ports: number[]) => void;
  onWebSearch: (query: string) => Promise<WebSearchResponseDto>;
  onReadPage: (url: string) => Promise<ReadPageResponseDto>;
  onImageSearch: (query: string) => Promise<ImageSearchResponseDto>;
  onOpenUrl: (url: string) => void;
  onClose: () => void;
}) {
  const [tabIndex, setTabIndex] = useState(0);
  const [failedOnly, setFailedOnly] = useState(false);
  const [frameIdx, setFrameIdx] = useState(0);

  // Policy rule form
  const [ruleScope, setRuleScope] = useState<"global" | "workspace" | "project">("project");
  const [ruleAction, setRuleAction] = useState<"read_url" | "execute_url" | "download_url">(
    "execute_url",
  );
  const [ruleEffect, setRuleEffect] = useState<"allow" | "ask" | "deny">("allow");
  const [ruleOrigin, setRuleOrigin] = useState("");
  const [portsInput, setPortsInput] = useState(devPorts.join(", "));
  const [lastSyncedPorts, setLastSyncedPorts] = useState(devPorts.join(", "));

  // Research tool state
  const [researchMode, setResearchMode] = useState<"web" | "read" | "images">("web");
  const [researchQuery, setResearchQuery] = useState("");
  const [researchBusy, setResearchBusy] = useState(false);
  const [researchError, setResearchError] = useState<string | null>(null);
  const [webResult, setWebResult] = useState<WebSearchResponseDto | null>(null);
  const [pageResult, setPageResult] = useState<ReadPageResponseDto | null>(null);
  const [imgResult, setImgResult] = useState<ImageSearchResponseDto | null>(null);

  const syncedPortsStr = devPorts.join(", ");
  if (syncedPortsStr !== lastSyncedPorts) {
    setLastSyncedPorts(syncedPortsStr);
    setPortsInput(syncedPortsStr);
  }

  const clampedFrameIdx = keyframes.length > 0 ? Math.min(frameIdx, keyframes.length - 1) : 0;
  const activeFrame = keyframes[clampedFrameIdx] ?? null;

  const consoleEntries = diagnostics?.console ?? [];
  const networkEntries = (diagnostics?.network ?? []).filter((n) => !failedOnly || n.failed);

  const runResearch = async () => {
    const q = researchQuery.trim();
    if (!q) return;
    setResearchBusy(true);
    setResearchError(null);
    try {
      if (researchMode === "web") {
        setWebResult(await onWebSearch(q));
      } else if (researchMode === "read") {
        setPageResult(await onReadPage(q));
      } else {
        setImgResult(await onImageSearch(q));
      }
    } catch (err) {
      setResearchError(err instanceof Error ? err.message : String(err));
    } finally {
      setResearchBusy(false);
    }
  };

  return (
    <section className="browser-drawer" aria-label="Browser DevTools and Policy">
      <header className="browser-drawer__head">
        <Tabs
          items={DRAWER_TABS.map((label, idx) => {
            if (idx === 0 && diagnostics && diagnostics.console_error_count > 0) {
              return { label, count: diagnostics.console_error_count };
            }
            if (idx === 1 && diagnostics && diagnostics.failed_request_count > 0) {
              return { label, count: diagnostics.failed_request_count };
            }
            if (idx === 3 && hostFacts && hostFacts.total_facts > 0) {
              return { label, count: hostFacts.total_facts };
            }
            if (idx === 4 && keyframes.length > 0) {
              return { label, count: keyframes.length };
            }
            return label;
          })}
          value={tabIndex}
          onChange={(idx) => {
            setTabIndex(idx);
            if (idx === 0 || idx === 1) onRefreshDiagnostics();
            if (idx === 2) onRefreshSnapshot();
            if (idx === 3) onRefreshHostFacts();
            if (idx === 4) onRefreshKeyframes();
          }}
          size="sm"
          ariaLabel="Browser inspector tabs"
        />
        <IconButton icon="x" label="Close DevTools drawer" size={22} iconSize={12} onClick={onClose} />
      </header>

      <ScrollArea className="browser-drawer__body">
        <div className="browser-drawer__content">
          {tabIndex === 0 && (
            <>
              <div className="browser-inline-form">
                <Button tone="secondary" size="compact" disabled={!hasActiveCdp} onClick={onRefreshDiagnostics}>
                  Refresh
                </Button>
                <Button tone="ghost" size="compact" disabled={!hasActiveCdp} onClick={onClearDiagnostics}>
                  Clear
                </Button>
                <span style={{ color: "var(--ink-soft)" }}>
                  Secrets, Bearer tokens &amp; cookies are redacted in Rust.
                </span>
              </div>
              {consoleEntries.length === 0 ? (
                <p style={{ margin: 0, color: "var(--ink-soft)" }}>
                  {hasActiveCdp ? "No console messages captured yet." : "Open a CDP session to capture console logs."}
                </p>
              ) : (
                consoleEntries.map((entry, idx) => (
                  <div
                    key={`${entry.ts}-${idx}`}
                    className={`browser-log-row${entry.level === "error" || entry.uncaught ? " browser-log-row--error" : entry.level === "warning" || entry.level === "warn" ? " browser-log-row--warn" : ""}`}
                  >
                    <Tag tone={entry.level === "error" || entry.uncaught ? "danger" : entry.level === "warn" ? "sun" : "neutral"}>
                      {entry.uncaught ? "uncaught" : entry.level}
                    </Tag>
                    <span>{entry.text}</span>
                  </div>
                ))
              )}
            </>
          )}

          {tabIndex === 1 && (
            <>
              <div className="browser-inline-form">
                <Button tone="secondary" size="compact" disabled={!hasActiveCdp} onClick={onRefreshDiagnostics}>
                  Refresh
                </Button>
                <Button
                  tone={failedOnly ? "primary" : "ghost"}
                  size="compact"
                  onClick={() => setFailedOnly((v) => !v)}
                >
                  {failedOnly ? "Showing failed only" : "Failed only"}
                </Button>
              </div>
              {networkEntries.length === 0 ? (
                <p style={{ margin: 0, color: "var(--ink-soft)" }}>
                  {hasActiveCdp ? "No matching network requests." : "Open a CDP session to capture network traffic."}
                </p>
              ) : (
                networkEntries.map((req) => (
                  <div
                    key={req.request_id}
                    className={`browser-log-row${req.failed ? " browser-log-row--error" : ""}`}
                  >
                    <Tag tone={req.failed ? "danger" : "neutral"}>
                      {req.status ?? (req.failed ? "ERR" : "…")}
                    </Tag>
                    <strong>{req.method}</strong>
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{req.url}</span>
                    {req.error_text && <span style={{ color: "var(--danger)" }}>{req.error_text}</span>}
                  </div>
                ))
              )}
            </>
          )}

          {tabIndex === 2 && (
            <>
              <div className="browser-inline-form">
                <Button tone="secondary" size="compact" disabled={!hasActiveCdp} onClick={onRefreshSnapshot}>
                  Capture AX Tree
                </Button>
                <Button
                  tone={showSom ? "primary" : "secondary"}
                  size="compact"
                  disabled={!hasActiveCdp}
                  onClick={onToggleSom}
                >
                  {showSom ? "Set-of-Mark: ON" : "Set-of-Mark: OFF"}
                </Button>
                {snapshot?.captcha_detected && <StatusBadge status="blocked">CAPTCHA detected</StatusBadge>}
              </div>
              {snapshot ? (
                <pre className="browser-ax-pre">{snapshot.text}</pre>
              ) : (
                <p style={{ margin: 0, color: "var(--ink-soft)" }}>
                  {hasActiveCdp
                    ? "Click Capture AX Tree to inspect deterministic @eN element refs."
                    : "AX Tree perception requires an active CDP session."}
                </p>
              )}
            </>
          )}

          {tabIndex === 3 && (
            <>
              <div className="browser-inline-form">
                <Button tone="secondary" size="compact" onClick={onRefreshHostFacts}>
                  Refresh Host Facts
                </Button>
                <span style={{ color: "var(--ink-soft)" }}>
                  Append-only SQLite table — cannot be forged by agents.
                </span>
              </div>
              <div className="browser-fact-grid">
                <div className="browser-fact-stat">
                  <span className="browser-fact-stat__label">Visited Origins</span>
                  <span className="browser-fact-stat__val">{hostFacts?.visited_origins.length ?? 0}</span>
                </div>
                <div className="browser-fact-stat">
                  <span className="browser-fact-stat__label">Blocked / Declined</span>
                  <span className="browser-fact-stat__val">
                    {(hostFacts?.blocked_origins.length ?? 0) + (hostFacts?.declined_origins.length ?? 0)}
                  </span>
                </div>
                <div className="browser-fact-stat">
                  <span className="browser-fact-stat__label">Vault Screenshots</span>
                  <span className="browser-fact-stat__val">{hostFacts?.verified_screenshot_shas.length ?? 0}</span>
                </div>
                <div className="browser-fact-stat">
                  <span className="browser-fact-stat__label">Errors / Failed</span>
                  <span className="browser-fact-stat__val">
                    {hostFacts?.console_error_count ?? 0} / {hostFacts?.failed_request_count ?? 0}
                  </span>
                </div>
              </div>
              {(hostFacts?.facts ?? []).slice(-25).reverse().map((fact) => (
                <div
                  key={fact.id}
                  className={`browser-log-row${fact.block_reason ? " browser-log-row--error" : ""}`}
                >
                  <Tag tone={fact.block_reason ? "danger" : fact.event_kind === "screenshot" ? "sun" : "neutral"}>
                    {fact.event_kind}
                  </Tag>
                  <span>{fact.url_redacted ?? fact.origin ?? "—"}</span>
                  {fact.vault_sha256 && (
                    <span style={{ color: "var(--ink-soft)" }}>sha:{fact.vault_sha256.slice(0, 10)}</span>
                  )}
                  {fact.block_reason && <span style={{ color: "var(--danger)" }}>{fact.block_reason}</span>}
                </div>
              ))}
            </>
          )}

          {tabIndex === 4 && (
            <div className="browser-replay">
              <div className="browser-inline-form">
                <Button tone="secondary" size="compact" disabled={!hasActiveCdp} onClick={onRefreshKeyframes}>
                  Load Keyframes
                </Button>
                <span style={{ color: "var(--ink-soft)" }}>
                  {keyframes.length} frame(s) captured (max 120/session)
                </span>
              </div>
              {activeFrame ? (
                <>
                  {/* eslint-disable-next-line @next/next/no-img-element */}
                  <img
                    className="browser-replay__preview"
                    src={`data:image/jpeg;base64,${activeFrame.data_base64}`}
                    alt={`Replay frame ${activeFrame.index + 1}`}
                  />
                  <div className="browser-replay__controls">
                    <Button
                      tone="secondary"
                      size="compact"
                      disabled={clampedFrameIdx <= 0}
                      onClick={() => setFrameIdx((i) => Math.max(0, i - 1))}
                    >
                      Prev
                    </Button>
                    <input
                      type="range"
                      className="browser-replay__slider"
                      min={0}
                      max={Math.max(0, keyframes.length - 1)}
                      value={clampedFrameIdx}
                      onChange={(ev) => setFrameIdx(Number(ev.target.value))}
                      aria-label="Replay frame scrubber"
                    />
                    <Button
                      tone="secondary"
                      size="compact"
                      disabled={clampedFrameIdx >= keyframes.length - 1}
                      onClick={() => setFrameIdx((i) => Math.min(keyframes.length - 1, i + 1))}
                    >
                      Next
                    </Button>
                    <span style={{ fontFamily: "var(--font-mono)" }}>
                      {clampedFrameIdx + 1}/{keyframes.length} · {activeFrame.label}
                    </span>
                  </div>
                </>
              ) : (
                <p style={{ margin: 0, color: "var(--ink-soft)" }}>
                  Navigate or perform actions in a CDP session to record scrubbable replay frames.
                </p>
              )}
            </div>
          )}

          {tabIndex === 5 && (
            <>
              <div className="browser-log-row">
                <strong>Runtimes:</strong>
                <span>
                  {runtimes.length > 0
                    ? runtimes.map((r) => `${r.name}${r.version ? ` (${r.version})` : ""}`).join(" · ")
                    : "No Chrome/Edge/Chromium binary detected"}
                </span>
              </div>

              <div className="browser-inline-form">
                <strong>Project Dev Ports:</strong>
                <input
                  className="browser-inline-input browser-inline-input--grow"
                  placeholder="3000, 5173, 8080"
                  value={portsInput}
                  onChange={(ev) => setPortsInput(ev.target.value)}
                  aria-label="Project allowed loopback dev ports"
                />
                <Button
                  tone="secondary"
                  size="compact"
                  onClick={() => onSaveDevPorts(parseDevPortsInput(portsInput))}
                >
                  Save Ports
                </Button>
              </div>

              <form
                className="browser-inline-form"
                onSubmit={(ev) => {
                  ev.preventDefault();
                  const glob = ruleOrigin.trim();
                  if (!glob) return;
                  onUpsertRule({
                    scope: ruleScope,
                    actionKind: ruleAction,
                    originGlob: glob,
                    effect: ruleEffect,
                  });
                  setRuleOrigin("");
                }}
              >
                <select
                  className="browser-inline-select"
                  value={ruleScope}
                  onChange={(ev) => setRuleScope(ev.target.value as "global" | "workspace" | "project")}
                  aria-label="Rule scope"
                >
                  <option value="project">project</option>
                  <option value="workspace">workspace</option>
                  <option value="global">global</option>
                </select>
                <select
                  className="browser-inline-select"
                  value={ruleAction}
                  onChange={(ev) =>
                    setRuleAction(ev.target.value as "read_url" | "execute_url" | "download_url")
                  }
                  aria-label="Rule action"
                >
                  <option value="execute_url">execute_url</option>
                  <option value="read_url">read_url</option>
                  <option value="download_url">download_url</option>
                </select>
                <select
                  className="browser-inline-select"
                  value={ruleEffect}
                  onChange={(ev) => setRuleEffect(ev.target.value as "allow" | "ask" | "deny")}
                  aria-label="Rule effect"
                >
                  <option value="allow">allow</option>
                  <option value="ask">ask</option>
                  <option value="deny">deny</option>
                </select>
                <input
                  className="browser-inline-input browser-inline-input--grow"
                  placeholder="docs.rs or localhost:3000"
                  value={ruleOrigin}
                  onChange={(ev) => setRuleOrigin(ev.target.value)}
                  aria-label="Origin glob"
                />
                <Button tone="primary" size="compact" type="submit">
                  Add Rule
                </Button>
              </form>

              {rules.map((rule) => (
                <div key={rule.id} className="browser-log-row" style={{ justifyContent: "space-between" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    <Tag tone={rule.effect === "deny" ? "danger" : rule.effect === "allow" ? "sun" : "neutral"}>
                      {rule.effect}
                    </Tag>
                    <span>
                      {rule.scope} · {rule.action_kind} · <strong>{rule.origin_glob}</strong>
                    </span>
                  </div>
                  <IconButton
                    icon="trash"
                    label={`Delete rule ${rule.origin_glob}`}
                    size={22}
                    iconSize={11}
                    onClick={() => onDeleteRule(rule.id)}
                  />
                </div>
              ))}
            </>
          )}

          {tabIndex === 6 && (
            <>
              <form
                className="browser-inline-form"
                onSubmit={(ev) => {
                  ev.preventDefault();
                  void runResearch();
                }}
              >
                <select
                  className="browser-inline-select"
                  value={researchMode}
                  onChange={(ev) => setResearchMode(ev.target.value as "web" | "read" | "images")}
                  aria-label="Research mode"
                >
                  <option value="web">Web Search</option>
                  <option value="read">Read Page</option>
                  <option value="images">Stock Images</option>
                </select>
                <input
                  className="browser-inline-input browser-inline-input--grow"
                  placeholder={researchMode === "read" ? "https://docs.rs/..." : "Search query…"}
                  value={researchQuery}
                  onChange={(ev) => setResearchQuery(ev.target.value)}
                  aria-label="Research query"
                />
                <Button tone="primary" size="compact" type="submit" disabled={researchBusy}>
                  {researchBusy ? "Running…" : "Go"}
                </Button>
              </form>
              {researchError && (
                <div className="browser-log-row browser-log-row--error">{researchError}</div>
              )}
              {researchMode === "web" && webResult && (
                <>
                  <div style={{ color: "var(--ink-soft)" }}>
                    Engine: <strong>{webResult.engine}</strong> ({webResult.results.length} hits)
                  </div>
                  {webResult.results.map((hit) => (
                    <div key={hit.url} className="browser-research-card">
                      <button
                        type="button"
                        className="browser-research-card__title"
                        onClick={() => onOpenUrl(hit.url)}
                      >
                        {hit.title}
                      </button>
                      <span className="browser-research-card__url">{hit.url}</span>
                      {hit.snippet && <span style={{ color: "var(--ink-muted)" }}>{hit.snippet}</span>}
                    </div>
                  ))}
                </>
              )}
              {researchMode === "read" && pageResult && (
                <div className="browser-research-card">
                  <strong>{pageResult.title || pageResult.url}</strong>
                  <span className="browser-research-card__url">{pageResult.url}</span>
                  <pre className="browser-ax-pre">{pageResult.content}</pre>
                </div>
              )}
              {researchMode === "images" && imgResult && (
                <>
                  <div style={{ color: "var(--ink-soft)" }}>
                    Source: <strong>{imgResult.source}</strong> ({imgResult.results.length} images)
                  </div>
                  {imgResult.results.map((hit) => (
                    <div key={hit.url} className="browser-research-card">
                      <button
                        type="button"
                        className="browser-research-card__title"
                        onClick={() => onOpenUrl(hit.url)}
                      >
                        {hit.alt || hit.url}
                      </button>
                      <span className="browser-research-card__url">
                        {hit.source}
                        {hit.attribution ? ` · ${hit.attribution}` : ""}
                      </span>
                    </div>
                  ))}
                </>
              )}
            </>
          )}
        </div>
      </ScrollArea>
    </section>
  );
}
