"use client";

import { useState } from "react";
import IconButton from "@/components/ui/IconButton";
import PillTab from "@/components/ui/PillTab";
import Tag from "@/components/ui/Tag";
import { HubErrorAlert } from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

export default function TerminalPane() {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const mcpQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });
  const [activeShell, setActiveShell] = useState<"pwsh" | "bun">("pwsh");
  const branch = project?.integration_branch ?? project?.base_branch ?? "—";
  const mcp = mcpQuery.data;

  return (
    <section className="right-pane right-pane--terminal" aria-label="Terminal">
      <header className="right-pane__bar right-pane__bar--terminal">
        <div className="right-pane__bar-left">
          <div className="right-pane__shell-tabs" role="tablist" aria-label="Shell tabs">
            <PillTab icon="terminal-2" label="pwsh" active={activeShell === "pwsh"} onSelect={() => setActiveShell("pwsh")} />
            <PillTab icon="terminal-2" label="bun" active={activeShell === "bun"} onSelect={() => setActiveShell("bun")} />
          </div>
          <IconButton icon="plus" label="New shell tab" size={22} iconSize={13} />
        </div>
        <div className="right-pane__bar-right">
          <Tag tone="neutral">{branch}</Tag>
          <IconButton icon="layout-columns" label="Split terminal" size={22} iconSize={13} />
          <IconButton icon="trash" label="Clear terminal" size={22} iconSize={13} />
          <IconButton icon="player-stop" label="Stop terminal" size={22} iconSize={13} />
        </div>
      </header>
      <div className="right-pane__terminal-output">
        <p className="right-pane__terminal-line right-pane__terminal-line--info">Hierarchy terminal · {activeShell}</p>
        <p className="right-pane__terminal-line right-pane__terminal-line--muted">
          PTY integration is not connected yet. Live Hub status is shown below.
        </p>
        {mcpQuery.error ? <HubErrorAlert error={mcpQuery.error} onRetry={mcpQuery.refresh} /> : null}
        {mcp ? (
          <>
            <p className={`right-pane__terminal-line ${mcp.running ? "right-pane__terminal-line--success" : "right-pane__terminal-line--muted"}`}>
              MCP server: {mcp.running ? `listening on ${mcp.url ?? `127.0.0.1:${mcp.port ?? "?"}`}` : "stopped"}
            </p>
            {mcp.error ? <p className="right-pane__terminal-line right-pane__terminal-line--muted">{mcp.error}</p> : null}
          </>
        ) : null}
        <p className="right-pane__terminal-line right-pane__terminal-line--muted">
          Project: {project?.name ?? "No project selected"} · branch {branch}
        </p>
        <div className="right-pane__terminal-prompt">
          <span className="right-pane__terminal-line--info">{activeShell} &gt;</span>
          <span className="right-pane__terminal-cursor" aria-hidden="true" />
        </div>
      </div>
      <footer className="right-pane__foot right-pane__foot--terminal">
        <span>{activeShell} · UTF-8 · {project?.repo_path ?? "No worktree"}</span>
        <span>{branch} · {mcp?.running ? `MCP :${mcp.port ?? "?"}` : "MCP stopped"}</span>
      </footer>
    </section>
  );
}
