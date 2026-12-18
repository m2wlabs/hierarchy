"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Search from "@/components/ui/Search";
import StatusBadge from "@/components/ui/StatusBadge";
import Tag from "@/components/ui/Tag";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

export default function BrowserPane() {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const mcpQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });
  const [url, setUrl] = useState("");
  const branch = project?.integration_branch ?? project?.base_branch ?? "—";

  return (
    <section className="right-pane right-pane--browser" aria-label="Browser">
      <header className="right-pane__bar right-pane__bar--browser">
        <IconButton icon="arrow-left" label="Back" size={22} iconSize={13} />
        <IconButton icon="arrow-right" label="Forward" size={22} iconSize={13} />
        <IconButton icon="refresh" label="Reload" size={22} iconSize={13} />
        <Search placeholder="http://localhost:3000" value={url} onChange={setUrl} shortcut="" icon="lock" radius="pill" size="sm" className="right-pane__url-search" />
        <Tag tone="sun">CDP</Tag>
        <IconButton icon="camera" label="Capture screenshot" size={22} iconSize={13} />
        <IconButton icon="external-link" label="Open externally" size={22} iconSize={13} />
      </header>
      <div className="right-pane__agent-strip">
        <div className="right-pane__agent-strip-copy">
          <StatusBadge status="pending">No active session</StatusBadge>
          <span>Agent browser control is not connected yet.</span>
        </div>
        <div className="right-pane__agent-strip-actions">
          <Button tone="secondary" size="compact" disabled>Take Over</Button>
          <Button tone="danger" size="compact" disabled>Stop</Button>
        </div>
      </div>
      <div className="right-pane__scroll right-pane__scroll--browser">
        <EmptyState icon="world" title="Browser standby" text="The in-app browser is not connected. CDP host facts will appear here when the browser phase ships." />
        <section className="right-pane__host-facts" aria-label="Browser Host Facts">
          <header className="right-pane__section-heading">
            <h3>Browser Host Facts</h3>
            <StatusBadge status={mcpQuery.data?.running ? "approved" : "pending"}>{mcpQuery.data?.running ? "Hub MCP running" : "Hub MCP stopped"}</StatusBadge>
          </header>
          <p className="right-pane__mono">project: {project?.name ?? "none"}</p>
          <p className="right-pane__mono">branch: {branch}</p>
          <p className="right-pane__mono">mcp: {mcpQuery.data?.url ?? "not listening"}</p>
          <p className="right-pane__mono">cdp: not connected</p>
        </section>
      </div>
      <footer className="right-pane__foot">
        <span>Console: not connected · 0 requests</span>
        <span>Dev Port · Standby</span>
      </footer>
    </section>
  );
}
