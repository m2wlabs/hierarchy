"use client";

import NavItem from "@/components/ui/NavItem";
import type { TablerIconName } from "@/components/ui/Icon";

export type SessionSection = "Chat" | "Tasks" | "Law" | "Evidence" | "Hooks";

const ITEMS: Array<{ label: SessionSection; icon: TablerIconName }> = [
  { label: "Chat", icon: "messages" },
  { label: "Tasks", icon: "list-check" },
  { label: "Law", icon: "scale" },
  { label: "Evidence", icon: "shield-check" },
  { label: "Hooks", icon: "webhook" },
];

export default function SessionNavigationCompact({
  value,
  onChange,
}: {
  value: SessionSection;
  onChange: (section: SessionSection) => void;
}) {
  return (
    <nav className="session-navigation-compact" aria-label="Session sections" role="tablist">
      {ITEMS.map(({ label, icon }) => (
        <NavItem key={label} icon={icon} label={label} hideIcon active={label === value} onClick={() => onChange(label)} />
      ))}
    </nav>
  );
}
