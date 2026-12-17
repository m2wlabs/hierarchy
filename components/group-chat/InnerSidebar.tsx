"use client";

import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import type { TablerIconName } from "@/components/ui/Icon";

type InnerNavEntry = {
  id: string;
  label: string;
  icon: TablerIconName;
  count: number;
  active?: boolean;
};

const INNER_NAV: InnerNavEntry[] = [
  { id: "chat", label: "Chat", icon: "messages", count: 6, active: true },
  { id: "tasks", label: "Tasks", icon: "list-check", count: 18 },
  { id: "law", label: "Law", icon: "scale", count: 3 },
  { id: "evidence", label: "Evidence", icon: "shield-check", count: 9 },
  { id: "hooks", label: "Hooks", icon: "webhook", count: 5 },
];

export default function InnerSidebar() {
  return (
    <aside className="sidebar-inner" aria-label="Chat navigation">
      <ScrollArea className="sidebar-inner__scroll">
        <nav className="sidebar-nav" aria-label="Chat sections">
          {INNER_NAV.map((item) => (
            <NavItem
              key={item.id}
              icon={item.icon}
              label={item.label}
              count={item.count}
              active={item.active}
            />
          ))}
        </nav>
      </ScrollArea>
    </aside>
  );
}
