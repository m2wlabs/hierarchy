"use client";

import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import IconButton from "@/components/ui/IconButton";
import PillTab from "@/components/ui/PillTab";
import Tag from "@/components/ui/Tag";
import { HubErrorAlert } from "@/components/dashboard/HubStates";
import type { TerminalRunDto } from "@/lib/hub/bindings/TerminalRunDto";
import { hub, HubError, type TerminalOutputEvent, type TerminalShell } from "@/lib/hub/client";
import { subscribe } from "@/lib/hub/events";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

type OutputLine = { kind: "command" | "stdout" | "stderr" | "meta" | "error"; text: string };

type TerminalTab = {
  id: number;
  shell: TerminalShell;
  title: string;
  lines: OutputLine[];
  running: boolean;
  runId: string | null;
  input: string;
  history: string[];
  historyIndex: number;
  lastRun: TerminalRunDto | null;
};

const SHELL_CYCLE: TerminalShell[] = ["pwsh", "bun", "cmd", "bash"];

function makeTab(id: number, shell: TerminalShell, title: string): TerminalTab {
  return {
    id,
    shell,
    title,
    lines: [],
    running: false,
    runId: null,
    input: "",
    history: [],
    historyIndex: -1,
    lastRun: null,
  };
}

function outputLines(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.replace(/\r$/, ""))
    .filter((line) => line.length > 0);
}

export default function TerminalPane() {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const mcpQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });
  const [nextId, setNextId] = useState(2);
  const [tabs, setTabs] = useState<TerminalTab[]>([makeTab(1, "pwsh", "pwsh")]);
  const [activeId, setActiveId] = useState(1);
  const [error, setError] = useState<HubError | null>(null);
  const activeTab = tabs.find((tab) => tab.id === activeId) ?? tabs[0];
  const branch = project?.integration_branch ?? project?.base_branch ?? "—";
  const mcp = mcpQuery.data;

  useEffect(() => {
    if (!available) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void subscribe("terminal.output", (event) => {
      if (disposed) return;
      const chunk = event.data as TerminalOutputEvent | null;
      if (!chunk) return;
      setTabs((items) =>
        items.map((tab) => {
          if (!tab.running) return tab;
          if (tab.runId !== null && tab.runId !== chunk.run_id) return tab;
          if (tab.runId === null && chunk.stream === "meta" && chunk.done) return tab;
          const runId = tab.runId ?? chunk.run_id;
          if (chunk.done) {
            const summary =
              chunk.killed
                ? chunk.timed_out
                  ? `timed out after ${chunk.duration_ms ?? 0}ms`
                  : `stopped after ${chunk.duration_ms ?? 0}ms`
                : `exit ${chunk.exit_code ?? "?"} · ${chunk.duration_ms ?? 0}ms`;
            return {
              ...tab,
              runId: null,
              running: false,
              lastRun: {
                run_id: chunk.run_id,
                exit_code: chunk.exit_code,
                duration_ms: chunk.duration_ms ?? 0,
                killed: chunk.killed,
                timed_out: chunk.timed_out,
              },
              lines: [...tab.lines, { kind: "meta", text: summary }],
            };
          }
          if (!chunk.text) return { ...tab, runId };
          return {
            ...tab,
            runId,
            lines: [
              ...tab.lines,
              ...outputLines(chunk.text).map((text) => ({
                kind: chunk.stream === "stderr" ? ("stderr" as const) : ("stdout" as const),
                text,
              })),
            ],
          };
        }),
      );
    })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {
        // Output streaming is best effort; command exit still resolves.
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [available]);

  const updateTab = (id: number, updater: (tab: TerminalTab) => TerminalTab) => {
    setTabs((items) => items.map((tab) => (tab.id === id ? updater(tab) : tab)));
  };

  const addTab = () => {
    const shell = SHELL_CYCLE[(nextId - 1) % SHELL_CYCLE.length];
    const baseTitle = shell;
    const duplicateCount = tabs.filter((tab) => tab.shell === shell).length;
    const title = duplicateCount ? `${baseTitle} ${duplicateCount + 1}` : baseTitle;
    const tab = makeTab(nextId, shell, title);
    setTabs((items) => [...items, tab]);
    setActiveId(nextId);
    setNextId((id) => id + 1);
  };

  const closeTab = (id: number) => {
    if (tabs.length <= 1) return;
    const index = tabs.findIndex((tab) => tab.id === id);
    const next = tabs.filter((tab) => tab.id !== id);
    setTabs(next);
    if (activeId === id) setActiveId(next[Math.min(index, next.length - 1)].id);
  };

  const clearTab = () => {
    updateTab(activeTab.id, (tab) => ({ ...tab, lines: [], lastRun: null }));
  };

  const runCommand = async (raw: string) => {
    const command = raw.trim();
    if (!command || !project || activeTab.running) return;
    setError(null);
    const tabId = activeTab.id;
    const shell = activeTab.shell;
    updateTab(tabId, (tab) => ({
      ...tab,
      input: "",
      running: true,
      runId: null,
      lastRun: null,
      history: [...tab.history, command],
      historyIndex: -1,
      lines: [...tab.lines, { kind: "command", text: command }],
    }));
    try {
      const result = await hub.terminalRun(project.id, shell, command);
      updateTab(tabId, (tab) => ({
        ...tab,
        running: false,
        runId: null,
        lastRun: result,
        lines: tab.lines.some((line) => line.kind === "meta" && line.text.startsWith("exit "))
          ? tab.lines
          : [
              ...tab.lines,
              {
                kind: "meta",
                text: result.killed
                  ? result.timed_out
                    ? `timed out after ${result.duration_ms}ms`
                    : `stopped after ${result.duration_ms}ms`
                  : `exit ${result.exit_code ?? "?"} · ${result.duration_ms}ms`,
              },
            ],
      }));
    } catch (caught) {
      const hubError = HubError.from(caught);
      setError(hubError);
      updateTab(tabId, (tab) => ({
        ...tab,
        running: false,
        runId: null,
        lines: [...tab.lines, { kind: "error", text: hubError.message }],
      }));
    }
  };

  const stopRun = async () => {
    if (!activeTab.runId) return;
    setError(null);
    try {
      await hub.terminalKill(activeTab.runId);
    } catch (caught) {
      setError(HubError.from(caught));
    }
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void runCommand(activeTab.input);
  };

  const onInputKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowUp") {
      const tab = activeTab;
      if (!tab.history.length) return;
      event.preventDefault();
      const nextIndex =
        tab.historyIndex < 0 ? tab.history.length - 1 : Math.max(0, tab.historyIndex - 1);
      updateTab(tab.id, (current) => ({
        ...current,
        historyIndex: nextIndex,
        input: current.history[nextIndex] ?? "",
      }));
    } else if (event.key === "ArrowDown") {
      const tab = activeTab;
      if (tab.historyIndex < 0) return;
      event.preventDefault();
      const nextIndex = tab.historyIndex + 1;
      if (nextIndex >= tab.history.length) {
        updateTab(tab.id, (current) => ({ ...current, historyIndex: -1, input: "" }));
      } else {
        updateTab(tab.id, (current) => ({
          ...current,
          historyIndex: nextIndex,
          input: current.history[nextIndex] ?? "",
        }));
      }
    }
  };

  return (
    <section className="right-pane right-pane--terminal" aria-label="Terminal">
      <header className="right-pane__bar right-pane__bar--terminal">
        <div className="right-pane__bar-left">
          <div className="right-pane__shell-tabs" role="tablist" aria-label="Shell tabs">
            {tabs.map((tab) => (
              <PillTab
                key={tab.id}
                icon="terminal-2"
                label={tab.title}
                active={tab.id === activeTab.id}
                onSelect={() => setActiveId(tab.id)}
              />
            ))}
          </div>
          <IconButton icon="plus" label="New shell tab" size={22} iconSize={13} onClick={addTab} />
          <IconButton
            icon="x"
            label="Close shell tab"
            size={22}
            iconSize={13}
            disabled={tabs.length <= 1}
            onClick={() => closeTab(activeTab.id)}
          />
        </div>
        <div className="right-pane__bar-right">
          <Tag tone="neutral">{branch}</Tag>
          <IconButton icon="trash" label="Clear terminal" size={22} iconSize={13} onClick={clearTab} />
          <IconButton
            icon="player-stop"
            label="Stop terminal"
            size={22}
            iconSize={13}
            disabled={!activeTab.running || !activeTab.runId}
            onClick={() => void stopRun()}
          />
        </div>
      </header>
      <div className="right-pane__terminal-output" aria-live="polite">
        <p className="right-pane__terminal-line right-pane__terminal-line--info">
          Hierarchy terminal · {activeTab.title} · {activeTab.shell}
        </p>
        {!project ? (
          <p className="right-pane__terminal-line right-pane__terminal-line--muted">
            Select a project to run commands in its repository folder.
          </p>
        ) : null}
        {error ? <HubErrorAlert error={error} /> : null}
        {activeTab.lines.map((line, index) => (
          <p
            key={`${index}-${line.kind}`}
            className={`right-pane__terminal-line right-pane__terminal-line--${
              line.kind === "command"
                ? "info"
                : line.kind === "stderr" || line.kind === "error"
                  ? "danger"
                  : line.kind === "meta"
                    ? "success"
                    : "muted"
            }`}
          >
            {line.kind === "command" ? `${activeTab.shell} > ${line.text}` : line.text}
          </p>
        ))}
        {activeTab.running ? (
          <p className="right-pane__terminal-line right-pane__terminal-line--muted">
            Running… {activeTab.runId ? `(${activeTab.runId.slice(0, 8)})` : "starting"}
          </p>
        ) : null}
        <form className="right-pane__terminal-prompt" onSubmit={submit}>
          <span className="right-pane__terminal-line--info">{activeTab.shell} &gt;</span>
          <input
            aria-label="Terminal command"
            className="right-pane__terminal-input"
            type="text"
            value={activeTab.input}
            placeholder={project ? "Enter a command and press Enter" : "No project selected"}
            disabled={!project || activeTab.running}
            onChange={(event) =>
              updateTab(activeTab.id, (tab) => ({
                ...tab,
                input: event.target.value,
                historyIndex: -1,
              }))
            }
            onKeyDown={onInputKeyDown}
          />
          <button
            type="submit"
            className="right-pane__terminal-run"
            aria-label="Run command"
            disabled={!project || activeTab.running || !activeTab.input.trim()}
          >
            Run
          </button>
        </form>
        {mcpQuery.error ? <HubErrorAlert error={mcpQuery.error} onRetry={mcpQuery.refresh} /> : null}
        {mcp ? (
          <p
            className={`right-pane__terminal-line ${
              mcp.running ? "right-pane__terminal-line--success" : "right-pane__terminal-line--muted"
            }`}
          >
            MCP server:{" "}
            {mcp.running
              ? `listening on ${mcp.url ?? `127.0.0.1:${mcp.port ?? "?"}`}`
              : "stopped"}
          </p>
        ) : null}
        {activeTab.lastRun ? (
          <p className="right-pane__terminal-line right-pane__terminal-line--muted">
            Last run: exit {activeTab.lastRun.exit_code ?? "?"} · {activeTab.lastRun.duration_ms}ms
            {activeTab.lastRun.killed ? " · stopped" : ""}
            {activeTab.lastRun.timed_out ? " · timed out" : ""}
          </p>
        ) : null}
      </div>
      <footer className="right-pane__foot right-pane__foot--terminal">
        <span>
          {activeTab.shell} · UTF-8 · {project?.repo_path ?? "No worktree"}
        </span>
        <span>
          {branch} · {mcp?.running ? `MCP :${mcp.port ?? "?"}` : "MCP stopped"}
        </span>
      </footer>
    </section>
  );
}
