"use client";

import { useState } from "react";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import Search from "@/components/ui/Search";
import StatusBadge from "@/components/ui/StatusBadge";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import type { RightTabId } from "./Titlebar";

const QUICK_ACTIONS: Array<{ id: RightTabId; label: string; icon: "files" | "file" | "terminal-2" | "world" | "message-plus" | "puzzle"; disclosure?: boolean }> = [
  { id: "review", label: "Review", icon: "files" },
  { id: "open-file", label: "Open File", icon: "file" },
  { id: "terminal", label: "Terminal", icon: "terminal-2" },
  { id: "browser", label: "Browser", icon: "world" },
  { id: "side-question", label: "Side Question", icon: "message-plus" },
  { id: "plugins", label: "Plugins", icon: "puzzle", disclosure: true },
];

export default function RightSidebar({ onSelectTab }: { onSelectTab: (id: RightTabId) => void }) {
  const { available } = useHub();
  const { project } = useHubWorkspace();
  const [query, setQuery] = useState("");
  const tasksQuery = useHubQuery(`tasks:${project?.id ?? "none"}`, () => hub.taskList({ projectId: project?.id }), { enabled: available && project !== null });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), { enabled: available });
  const tasks = (tasksQuery.data ?? []).filter((task) => task.state === "claimed" || task.state === "in_progress" || task.state === "in_review");
  const openEscalations = (escalationsQuery.data ?? []).filter((item) => item.status === "open");
  const pendingCount = tasks.length + openEscalations.length;
  const matches = (item: (typeof QUICK_ACTIONS)[number]) => item.label.toLowerCase().includes(query.trim().toLowerCase());

  return (
    <aside className="right-sidebar" aria-label="Right pane launcher">
      <div className="right-sidebar__search-row">
        <Search placeholder="Search or enter a URL" shortcut="" variant="flat" value={query} onChange={setQuery} />
        <IconButton icon="dots-vertical" label="Right pane options" size={32} iconSize={16} />
      </div>
      <ScrollArea className="right-sidebar__scroll">
        <div className="right-sidebar__content">
          <nav className="right-sidebar__quick-actions" aria-label="Quick actions">
            {QUICK_ACTIONS.filter(matches).map((item) => (
              <NavItem key={item.id} icon={item.icon} label={item.label} showDisclosure={item.disclosure} onClick={() => onSelectTab(item.id)} />
            ))}
          </nav>
          <section className="right-sidebar__background-tasks" aria-label="Background Tasks">
            <header className="right-sidebar__tasks-heading">
              <h2>Background Tasks</h2>
              <StatusBadge status="pending" className="right-sidebar__task-count">{pendingCount}</StatusBadge>
            </header>
            {tasksQuery.loading && !tasksQuery.data ? <LoadingLine /> : null}
            {tasksQuery.error ? <HubErrorAlert error={tasksQuery.error} onRetry={tasksQuery.refresh} /> : null}
            {escalationsQuery.error ? <HubErrorAlert error={escalationsQuery.error} onRetry={escalationsQuery.refresh} /> : null}
            <div className="right-sidebar__task-list">
              {tasks.slice(0, 4).map((task) => (
                <NavItem key={task.id} icon="terminal-2" label={task.title} onClick={() => onSelectTab("review")} />
              ))}
              {openEscalations.slice(0, 2).map((item) => (
                <NavItem key={item.id} icon="alert-triangle" label={`Escalation · ${item.reason ?? item.task_id.slice(0, 8)}`} onClick={() => onSelectTab("review")} />
              ))}
            </div>
            {!pendingCount && !tasksQuery.loading ? <p className="right-sidebar__empty-note">No active background tasks.</p> : null}
            <Button tone="ghost" size="sm" className="right-sidebar__see-all" onClick={() => onSelectTab("review")}>See all</Button>
          </section>
        </div>
      </ScrollArea>
    </aside>
  );
}
