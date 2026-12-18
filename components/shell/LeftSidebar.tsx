"use client";

import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import IconButton from "@/components/ui/IconButton";
import { TablerIcon, type TablerIconName } from "@/components/ui/Icon";
import NavItem from "@/components/ui/NavItem";
import ProjectMenu, { type ProjectMenuAction } from "@/components/ui/ProjectMenu";
import ScrollArea from "@/components/ui/ScrollArea";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { useAppShell } from "./AppShell";

export type LeftSidebarPage =
  | "overview"
  | "group-chat"
  | "review"
  | "vault"
  | "hooks"
  | "escalations"
  | "agents"
  | "audit";

export type LeftSidebarProps = {
  activePage?: LeftSidebarPage;
  onNavigate?: (page: Exclude<LeftSidebarPage, "group-chat">) => void;
};

type MainNavEntry = {
  id: LeftSidebarPage | "architecture" | "memory";
  label: string;
  icon: TablerIconName;
  count?: number;
  href?: string;
};

export default function LeftSidebar({
  activePage = "overview",
  onNavigate,
}: LeftSidebarProps) {
  const { openSettings } = useAppShell();
  const { available } = useHub();
  const { workspaces, workspace, projects, project, setWorkspace, setProject } =
    useHubWorkspace();
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuPos, setMenuPos] = useState({ left: 0, top: 0 });
  const menuButtonRef = useRef<HTMLButtonElement>(null);

  const projectId = project?.id ?? null;
  const tasksQuery = useHubQuery(
    `tasks:${projectId ?? "none"}`,
    () => hub.taskList({ projectId: projectId ?? undefined }),
    { enabled: available && projectId !== null },
  );
  const reviewQuery = useHubQuery(
    `reviewQueue:${projectId ?? "all"}`,
    () => hub.reviewQueue(projectId ?? undefined),
    { enabled: available },
  );
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), {
    enabled: available,
  });
  const hooksQuery = useHubQuery("hooks", () => hub.hooksList(), { enabled: available });
  const auditQuery = useHubQuery("auditCount", () => hub.auditList({}, 1, 0), {
    enabled: available,
  });

  const openEscalations = (escalationsQuery.data ?? []).filter(
    (item) => item.status === "open",
  );

  const MAIN_NAV: MainNavEntry[] = [
    {
      id: "overview",
      label: "Overview",
      icon: "dashboard",
      count: tasksQuery.data?.length,
      href: undefined,
    },
    { id: "architecture", label: "Architecture", icon: "sitemap" },
    { id: "group-chat", label: "Group Chat", icon: "messages", href: "/group-chat" },
    { id: "review", label: "Review Queue", icon: "scale", count: reviewQuery.data?.length },
    { id: "vault", label: "Evidence Vault", icon: "shield-check" },
    { id: "hooks", label: "Skills & Hooks", icon: "sparkles", count: hooksQuery.data?.length },
    {
      id: "escalations",
      label: "Escalations",
      icon: "alert-triangle",
      count: openEscalations.length,
    },
    { id: "agents", label: "Agents & Tokens", icon: "key" },
    { id: "audit", label: "Audit Log", icon: "history", count: auditQuery.data?.total },
    { id: "memory", label: "Memory", icon: "brain" },
  ];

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

  const handleProjectAction = async (action: ProjectMenuAction) => {
    setMenuOpen(false);
    if (!project) return;
    if (action === "pin") {
      await hub.settingsSet("computer", null, "ui.pinned_project_id", project.id).catch(() => {});
      return;
    }
    if (action === "copy") {
      await navigator.clipboard?.writeText(project.name).catch(() => {});
      return;
    }
    if (action === "settings") {
      openSettings("workspace");
      return;
    }
    if (action === "explorer") {
      await hub.projectReveal(project.id).catch(() => {});
    }
    // "delete" is disabled: the Hub has no project delete command yet.
  };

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
                disabled={item.id === "architecture" || item.id === "memory"}
                onClick={
                  item.id === "group-chat" || item.id === "architecture" || item.id === "memory"
                    ? undefined
                    : () => onNavigate?.(item.id as Exclude<LeftSidebarPage, "group-chat">)
                }
              />
            ))}
          </nav>

          <div className="sidebar-projects">
            <div className="projects-head">
              <span className="projects-head__title">Workspaces</span>
              <span className="projects-head__action" aria-hidden="true">
                <TablerIcon name="adjustments" size={14} />
              </span>
            </div>

            {workspaces.length === 0 ? (
              <p className="projects-head__title" style={{ padding: "4px 8px" }}>
                No workspaces yet
              </p>
            ) : (
              workspaces.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={`project-row${item.id === workspace?.id ? " project-row--active" : ""}`}
                  aria-pressed={item.id === workspace?.id}
                  onClick={() => setWorkspace(item.id)}
                >
                  <span className="project-row__icon">
                    <TablerIcon name="stack-2" size={15} />
                  </span>
                  <span className="project-row__label">{item.name}</span>
                </button>
              ))
            )}

            <div className="projects-head">
              <span className="projects-head__title">Projects</span>
            </div>

            {projects.length === 0 ? (
              <p className="projects-head__title" style={{ padding: "4px 8px" }}>
                No projects yet
              </p>
            ) : (
              projects.map((item) => {
                const active = item.id === project?.id;
                return (
                  <div
                    key={item.id}
                    className={`project-row${active ? " project-row--active" : ""}`}
                  >
                    <button
                      type="button"
                      className="project-row__label"
                      style={{ background: "none", border: 0, color: "inherit", textAlign: "left", cursor: "pointer", padding: 0 }}
                      aria-pressed={active}
                      onClick={() => setProject(item.id)}
                    >
                      {item.name}
                    </button>
                    {active ? (
                      <>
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
                          <IconButton
                            icon="plus"
                            label="New project"
                            size={24}
                            radius="pill"
                            iconSize={16}
                            onClick={() => onNavigate?.("overview")}
                          />
                        </span>
                      </>
                    ) : null}
                  </div>
                );
              })
            )}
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
              <ProjectMenu
                onAction={(action) => void handleProjectAction(action)}
                disabled={{ delete: "Deleting projects is not available yet" }}
              />
            </div>,
            document.body,
          )
        : null}
    </aside>
  );
}
