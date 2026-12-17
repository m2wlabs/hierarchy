"use client";

import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import IconButton from "@/components/ui/IconButton";
import { TablerIcon, type TablerIconName } from "@/components/ui/Icon";
import NavItem from "@/components/ui/NavItem";
import ProjectMenu from "@/components/ui/ProjectMenu";
import ScrollArea from "@/components/ui/ScrollArea";
import { useAppShell } from "./AppShell";

export type LeftSidebarPage = "overview" | "group-chat";

export type LeftSidebarProps = {
  activePage?: LeftSidebarPage;
};

type MainNavEntry = {
  id: "overview" | "architecture" | "group-chat" | "memory" | "audit-log";
  label: string;
  icon: TablerIconName;
  count: number;
  href?: string;
};

const MAIN_NAV: MainNavEntry[] = [
  { id: "overview", label: "Overview", icon: "dashboard", count: 4, href: "/" },
  { id: "architecture", label: "Architecture", icon: "sitemap", count: 12 },
  { id: "group-chat", label: "Group Chat", icon: "messages", count: 6, href: "/group-chat" },
  { id: "memory", label: "Memory", icon: "brain", count: 24 },
  { id: "audit-log", label: "Audit Log", icon: "history", count: 128 },
];

const SESSIONS = [
  { label: "Casual Greeting", time: "2h", active: true },
  { label: "Optimizing AI Workflow", time: "4d", active: false },
  { label: "Casual Greeting", time: "5d", active: false },
];

export default function LeftSidebar({ activePage = "overview" }: LeftSidebarProps) {
  const { openSettings } = useAppShell();
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuPos, setMenuPos] = useState({ left: 0, top: 0 });
  const menuButtonRef = useRef<HTMLButtonElement>(null);

  const toggleProjectMenu = () => {
    if (menuOpen) {
      setMenuOpen(false);
      return;
    }
    const rect = menuButtonRef.current?.getBoundingClientRect();
    if (rect) setMenuPos({ left: Math.max(8, rect.right - 232), top: rect.bottom + 4 });
    setMenuOpen(true);
  };

  useEffect(() => {
    if (!menuOpen) return;

    const close = () => setMenuOpen(false);
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest(".project-menu")) return;
      if (target?.closest("[data-project-menu-trigger]")) return;
      close();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };

    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close, true);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [menuOpen]);

  return (
    <aside className="sidebar-left" aria-label="Workspace navigation">
      <ScrollArea className="sidebar-left__scroll">
        <div className="sidebar-left__content">
          <nav className="sidebar-nav" aria-label="Primary">
            {MAIN_NAV.map((item) => (
              <NavItem
                key={item.id}
                icon={item.icon}
                label={item.label}
                count={item.count}
                active={item.id === activePage}
                href={item.href}
              />
            ))}
          </nav>

          <div className="sidebar-projects">
            <div className="projects-head">
              <span className="projects-head__title">Projects</span>
              <span className="projects-head__action" aria-hidden="true">
                <TablerIcon name="adjustments" size={14} />
              </span>
            </div>

            <button type="button" className="project-row">
              <span className="project-row__icon">
                <TablerIcon name="folder" size={15} />
              </span>
              <span className="project-row__label">traderzeye</span>
            </button>
            <button type="button" className="project-row">
              <span className="project-row__icon">
                <TablerIcon name="folder" size={15} />
              </span>
              <span className="project-row__label">Lekkegaan</span>
            </button>

            <div className="project-row project-row--active">
              <span className="project-row__icon">
                <TablerIcon name="folder-filled" size={15} />
              </span>
              <span className="project-row__label">aurer</span>
              <span className="project-row__spacer" />
              <span className="project-row__actions">
                <button
                  ref={menuButtonRef}
                  type="button"
                  className="h-icon-btn h-icon-btn--solid h-icon-btn--pill"
                  style={{ width: 24, height: 24 }}
                  aria-label="Project actions"
                  aria-haspopup="menu"
                  aria-expanded={menuOpen}
                  data-project-menu-trigger
                  onClick={toggleProjectMenu}
                >
                  <TablerIcon name="dots-vertical" size={16} />
                </button>
                <IconButton icon="plus" label="New session" size={24} radius="pill" iconSize={16} />
              </span>
            </div>

            {SESSIONS.map((session, index) => (
              <button
                key={`${session.label}-${index}`}
                type="button"
                className={`session-row${session.active ? " session-row--active" : ""}`}
              >
                <span className="session-row__indent" aria-hidden="true" />
                <span className="session-row__label">{session.label}</span>
                <span className="session-row__spacer" />
                <span className="session-row__time">{session.time}</span>
              </button>
            ))}

            <button type="button" className="project-row">
              <span className="project-row__icon">
                <TablerIcon name="folder" size={15} />
              </span>
              <span className="project-row__label">traderz-charts</span>
            </button>
          </div>
        </div>
      </ScrollArea>

      <div className="sidebar-left__footer">
        <NavItem icon="settings" label="Settings" onClick={() => openSettings()} />
      </div>

      {menuOpen && typeof document !== "undefined"
        ? createPortal(
            <div
              style={{
                position: "fixed",
                left: menuPos.left,
                top: menuPos.top,
                zIndex: 120,
              }}
            >
              <ProjectMenu onAction={() => setMenuOpen(false)} />
            </div>,
            document.body,
          )
        : null}
    </aside>
  );
}
