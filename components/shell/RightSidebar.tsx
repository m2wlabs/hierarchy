"use client";

import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import type { TablerIconName } from "@/components/ui/Icon";
import { useAppShell } from "./AppShell";

type WorkspaceNavEntry = {
  id: string;
  label: string;
  icon: TablerIconName;
  count?: number;
  href?: string;
  active?: boolean;
};

const WORKSPACE_NAV: WorkspaceNavEntry[] = [
  { id: "overview", label: "Overview", icon: "dashboard", count: 4, href: "/", active: true },
  { id: "system-canvas", label: "System Canvas", icon: "sitemap", count: 12 },
  { id: "spec-studio", label: "Spec Studio", icon: "file-text", count: 2 },
  { id: "tasks", label: "Tasks", icon: "list-check", count: 18 },
  { id: "group-chat", label: "Group Chat", icon: "messages", count: 6, href: "/group-chat" },
  { id: "evidence-vault", label: "Evidence Vault", icon: "shield-check", count: 9 },
  { id: "memory", label: "Memory", icon: "brain", count: 24 },
  { id: "skills-hooks", label: "Skills & Hooks", icon: "sparkles", count: 5 },
  { id: "audit-log", label: "Audit Log", icon: "history", count: 128 },
];

export default function RightSidebar() {
  const { openSettings } = useAppShell();

  return (
    <aside className="sidebar-right" aria-label="Workspace tools">
      <ScrollArea className="sidebar-right__scroll">
        <nav className="sidebar-nav" aria-label="Tools">
          {WORKSPACE_NAV.map((item) => (
            <NavItem
              key={item.id}
              icon={item.icon}
              label={item.label}
              count={item.count}
              active={item.active}
              href={item.href}
            />
          ))}
        </nav>
      </ScrollArea>
      <div className="sidebar-right__footer">
        <NavItem icon="settings" label="Settings" onClick={() => openSettings()} />
      </div>
    </aside>
  );
}
