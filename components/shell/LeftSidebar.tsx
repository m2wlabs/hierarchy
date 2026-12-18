"use client";

import { useEffect, useState } from "react";
import IconButton from "@/components/ui/IconButton";
import { TablerIcon } from "@/components/ui/Icon";
import NavItem from "@/components/ui/NavItem";
import ProjectMenu, { type ProjectMenuAction } from "@/components/ui/ProjectMenu";
import ScrollArea from "@/components/ui/ScrollArea";
import { hub } from "@/lib/hub/client";
import { useHub, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { useAppShell } from "./AppShell";

export type LeftSidebarPage =
  | "new-conversation"
  | "architecture"
  | "memory"
  | "audit"
  | "chat"
  | "tasks"
  | "law"
  | "evidence"
  | "hooks";

export type LeftSidebarProps = {
  activePage?: LeftSidebarPage;
  onNavigate?: (page: LeftSidebarPage) => void;
  onCreateWorkspace?: () => void;
  onCreateProject?: () => void;
  activeConversationId?: string | null;
  onSelectConversation?: (conversationId: string) => void;
};

const PRIMARY = [
  { id: "new-conversation", label: "New Conversation", icon: "edit" },
  { id: "architecture", label: "Architecture", icon: "sitemap" },
  { id: "memory", label: "Memory", icon: "brain" },
  { id: "audit", label: "Audit Log", icon: "history" },
] as const;

const SESSION_PAGES: LeftSidebarPage[] = ["chat", "tasks", "law", "evidence", "hooks"];

function relativeTime(ms: number | null | undefined): string {
  if (!ms) return "—";
  const diff = Date.now() - ms;
  if (diff < 60_000) return "now";
  const minutes = Math.floor(diff / 60_000);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  return `${days}d`;
}

export default function LeftSidebar({
  activePage = "new-conversation",
  onNavigate,
  onCreateWorkspace,
  onCreateProject,
  activeConversationId = null,
  onSelectConversation,
}: LeftSidebarProps) {
  const { openSettings } = useAppShell();
  const { available } = useHub();
  const { workspaces, workspace, projects, project, setWorkspace, setProject } = useHubWorkspace();
  const [menuOpen, setMenuOpen] = useState(false);
  const [workspacePickerOpen, setWorkspacePickerOpen] = useState(false);
  const [collapsedId, setCollapsedId] = useState<string | null>(null);
  const auditQuery = useHubQuery("auditCount", () => hub.auditList({}, 1, 0), { enabled: available });
  const conversationsQuery = useHubQuery(
    `conversations:${project?.id ?? "none"}`,
    () => hub.conversationList(project?.id ?? ""),
    { enabled: available && Boolean(project?.id) },
  );
  const conversations = conversationsQuery.data ?? [];
  const expandedId = project && collapsedId !== project.id ? project.id : null;

  useEffect(() => {
    if (!menuOpen && !workspacePickerOpen) return;
    const close = () => { setMenuOpen(false); setWorkspacePickerOpen(false); };
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest(".project-menu, .workspace-picker, [data-project-menu-trigger], [data-workspace-picker-trigger]")) return;
      close();
    };
    const onKeyDown = (event: KeyboardEvent) => { if (event.key === "Escape") close(); };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", close);
    };
  }, [menuOpen, workspacePickerOpen]);

  const handleProjectAction = async (action: ProjectMenuAction) => {
    setMenuOpen(false);
    if (!project) return;
    if (action === "pin") await hub.settingsSet("computer", null, "ui.pinned_project_id", project.id).catch(() => {});
    if (action === "copy") await navigator.clipboard?.writeText(project.name).catch(() => {});
    if (action === "settings") openSettings("workspace");
    if (action === "explorer") await hub.projectReveal(project.id).catch(() => {});
  };

  const toggleProject = (id: string) => {
    if (project?.id === id) {
      if (collapsedId === id) {
        setCollapsedId(null);
        onNavigate?.("chat");
      } else {
        setCollapsedId(id);
      }
      return;
    }
    setProject(id);
    setCollapsedId(null);
    onNavigate?.("chat");
  };

  return (
    <aside className="sidebar-left" aria-label="Workspace navigation">
      <ScrollArea className="sidebar-left__scroll">
        <div className="sidebar-left__content">
          <nav className="sidebar-nav" aria-label="Primary">
            {PRIMARY.map((item) => (
              <NavItem
                key={item.id}
                icon={item.icon}
                label={item.label}
                active={activePage === item.id}
                count={item.id === "audit" ? auditQuery.data?.total : undefined}
                onClick={() => onNavigate?.(item.id)}
              />
            ))}
          </nav>
          <section className="sidebar-projects" aria-label="Projects">
            <div className="projects-head">
              <span className="projects-head__title">Projects</span>
              <span className="projects-head__actions">
                {workspace && onCreateProject ? (
                  <IconButton
                    icon="plus"
                    label="New project"
                    size={24}
                    iconSize={14}
                    onClick={onCreateProject}
                  />
                ) : null}
                <IconButton
                  icon="adjustments"
                  label="Choose workspace"
                  size={24}
                  iconSize={14}
                  data-workspace-picker-trigger
                  onClick={() => setWorkspacePickerOpen((open) => !open)}
                />
              </span>
            </div>
            {projects.map((item) => {
              const active = item.id === project?.id;
              const expanded = item.id === expandedId;
              const sessionActive = active && SESSION_PAGES.includes(activePage);
              return (
                <div key={item.id} className="project-group">
                  <div className={`project-row${active ? " project-row--active" : ""}`}>
                    <button
                      type="button"
                      className="project-row__select"
                      aria-pressed={active}
                      aria-expanded={expanded}
                      onClick={() => toggleProject(item.id)}
                    >
                      <span className="project-row__icon"><TablerIcon name={active || expanded ? "folder-filled" : "folder"} size={15} /></span>
                      <span className="project-row__label">{item.name}</span>
                    </button>
                    {active || expanded ? (
                      <span className="project-row__actions">
                        <IconButton icon="dots-vertical" label="Project actions" size={24} iconSize={15} radius="pill" className="project-row__menu-btn" aria-haspopup="menu" aria-expanded={menuOpen} data-project-menu-trigger onClick={() => setMenuOpen((open) => !open)} />
                        <IconButton icon="plus" label="New conversation" size={24} iconSize={15} radius="pill" onClick={() => onNavigate?.("new-conversation")} />
                      </span>
                    ) : null}
                  </div>
                  {expanded ? (
                    conversations.length > 0 ? conversations.map((conversation) => {
                      const selected = active && activeConversationId === conversation.id;
                      return (
                        <button
                          key={conversation.id}
                          type="button"
                          className={`session-row${selected && activePage === "chat" ? " session-row--active" : ""}`}
                          aria-current={selected && activePage === "chat" ? "page" : undefined}
                          onClick={() => {
                            setProject(item.id);
                            onSelectConversation?.(conversation.id);
                            onNavigate?.("chat");
                          }}
                        >
                          <span className="session-row__indent" aria-hidden="true" />
                          <span className="session-row__label">{conversation.title || "Group Chat"}</span>
                          <span className="session-row__spacer" />
                          <span className="session-row__time">{relativeTime(conversation.updated_at)}</span>
                        </button>
                      );
                    }) : (
                      <button
                        type="button"
                        className={`session-row${sessionActive ? " session-row--active" : ""}`}
                        aria-current={sessionActive ? "page" : undefined}
                        onClick={() => { setProject(item.id); onNavigate?.("chat"); }}
                      >
                        <span className="session-row__indent" aria-hidden="true" />
                        <span className="session-row__label">Group Chat</span>
                        <span className="session-row__spacer" />
                        <span className="session-row__time">{relativeTime(item.updated_at)}</span>
                      </button>
                    )
                  ) : null}
                </div>
              );
            })}
            {projects.length === 0 ? <p className="projects-empty">No projects yet</p> : null}
            {menuOpen ? <div className="project-menu-popover"><ProjectMenu onAction={(action) => void handleProjectAction(action)} disabled={{ delete: "Deleting projects is not available yet" }} /></div> : null}
          </section>
        </div>
      </ScrollArea>
      <div className="sidebar-left__footer"><NavItem icon="settings" label="Settings" onClick={() => openSettings()} /></div>
      {workspacePickerOpen ? (
        <div className="workspace-picker" role="menu" aria-label="Workspaces">
          {workspaces.map((item) => (
            <button key={item.id} type="button" role="menuitemradio" aria-checked={item.id === workspace?.id} onClick={() => { setWorkspace(item.id); setWorkspacePickerOpen(false); }}>
              {item.name}
            </button>
          ))}
          {workspaces.length === 0 ? <span className="workspace-picker__empty">No workspaces yet</span> : null}
          <button
            type="button"
            className="workspace-picker__new"
            onClick={() => {
              setWorkspacePickerOpen(false);
              if (onCreateWorkspace) onCreateWorkspace();
              else onNavigate?.("new-conversation");
            }}
          >
            New workspace
          </button>
        </div>
      ) : null}
    </aside>
  );
}
