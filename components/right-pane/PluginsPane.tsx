"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Search from "@/components/ui/Search";
import StatusBadge from "@/components/ui/StatusBadge";
import Switch from "@/components/ui/Switch";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { TablerIcon } from "@/components/ui/Icon";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";

export default function PluginsPane() {
  const { available } = useHub();
  const statusQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });
  const start = useHubMutation(() => hub.mcpStart());
  const stop = useHubMutation(() => hub.mcpStop());
  const [filter, setFilter] = useState(0);
  const [query, setQuery] = useState("");
  const running = statusQuery.data?.running ?? false;

  const toggle = async (enabled: boolean) => {
    const result = await (enabled ? start.run() : stop.run());
    if (result) statusQuery.refresh();
  };

  const filters = ["All", "On", "MCP"];
  const showHub = (filter === 0 || (filter === 1 && running) || filter === 2) && "hierarchy hub mcp".includes(query.trim().toLowerCase());
  const showBrowser = filter === 0 && "browser cdp".includes(query.trim().toLowerCase());

  return (
    <section className="right-pane right-pane--plugins" aria-label="Plugins">
      <header className="right-pane__bar right-pane__bar--plugins">
        <div className="right-pane__bar-left right-pane__bar-left--grow">
          <Search placeholder="Search plugins" value={query} onChange={setQuery} shortcut="" size="sm" radius="sm" />
          <Tabs size="sm" items={filters} value={filter} onChange={setFilter} ariaLabel="Plugin filters" />
        </div>
        <Button tone="primary" size="compact" disabled>+ Install</Button>
      </header>
      <div className="right-pane__scroll right-pane__scroll--plugins">
        {statusQuery.loading && !statusQuery.data ? <LoadingLine /> : null}
        {statusQuery.error ? <HubErrorAlert error={statusQuery.error} onRetry={statusQuery.refresh} /> : null}
        {start.error ? <HubErrorAlert error={start.error} /> : null}
        {stop.error ? <HubErrorAlert error={stop.error} /> : null}
        {showHub ? (
          <article className="right-pane__plugin-card">
            <div className="right-pane__plugin-head">
              <span className="right-pane__plugin-icon"><TablerIcon name="puzzle" size={15} /></span>
              <div className="right-pane__plugin-copy">
                <h3>Hierarchy Hub MCP</h3>
                <p>{running ? `Connected · ${statusQuery.data?.url ?? `port ${statusQuery.data?.port ?? "—"}`}` : "Local Hub connection"}</p>
              </div>
              <Switch aria-label="Toggle Hierarchy Hub MCP" checked={running} disabled={start.pending || stop.pending || !statusQuery.data} onChange={(enabled) => void toggle(enabled)} />
            </div>
            <div className="right-pane__plugin-tags">
              <Tag tone="neutral">MCP</Tag>
              <StatusBadge status={running ? "approved" : "pending"}>{running ? "On" : "Off"}</StatusBadge>
            </div>
          </article>
        ) : null}
        {showBrowser ? (
          <article className="right-pane__plugin-card right-pane__plugin-card--upcoming">
            <div className="right-pane__plugin-head">
              <span className="right-pane__plugin-icon"><TablerIcon name="world" size={15} /></span>
              <div className="right-pane__plugin-copy">
                <h3>Browser CDP</h3>
                <p>In-app browser control is not connected yet.</p>
              </div>
              <Switch aria-label="Toggle Browser CDP" checked={false} disabled onChange={() => {}} />
            </div>
            <div className="right-pane__plugin-tags">
              <Tag tone="neutral">CDP</Tag>
              <StatusBadge status="pending">Upcoming</StatusBadge>
            </div>
          </article>
        ) : null}
        {!showHub && !showBrowser ? <EmptyState icon="puzzle" title="No plugins found" text="Installed integrations will be listed here." /> : null}
      </div>
      <footer className="right-pane__foot">
        <span>{running ? "1 enabled" : "0 enabled"} · Audited</span>
        <span>MCP 2025-06 · Loopback</span>
      </footer>
    </section>
  );
}
