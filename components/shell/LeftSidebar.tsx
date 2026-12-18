"use client";

import { useEffect, useMemo, useState, type MouseEvent } from "react";
import { createPortal } from "react-dom";
import ChatMenu, { type ChatMenuAction } from "@/components/ui/ChatMenu";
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
  onNewConversation?: (projectId?: string) => void;
  onDeleteConversation?: (conversationId: string, nextConversationId: string | null) => void;
  onSplitConversation?: (conversationId: string, pane: "side-question" | "review") => void;
  onProjectDeleted?: (projectId: string) => void;
};

const PRIMARY = [
  { id: "new-conversation", label: "New Conversation", icon: "edit" },
  { id: "architecture", label: "Architecture", icon: "sitemap" },
  { id: "memory", label: "Memory", icon: "brain" },
  { id: "audit", label: "Audit Log", icon: "history" },
] as const;

const KEY_PINNED_CONVERSATIONS = "ui.pinned_conversations";
const KEY_UNREAD_CONVERSATIONS = "ui.unread_conversations";
const KEY_PINNED_PROJECT = "ui.pinned_project_id";

type ProjectMenuAnchor = {
  projectId: string;
  top: number;
  left: number;
};

type ChatMenuAnchor = {
  conversationId: string;
  projectId: string;
  top: number;
  left: number;
};

type ChatHoverPreview = {
  conversationId: string;
  title: string;
  projectName: string;
  updatedAt: number;
  top: number;
  left: number;
};

type WorkspacePickerAnchor = {
  top: number;
  left: number;
};

function clampMenuPosition(rect: DOMRect, menuWidth: number, menuHeight: number): { top: number; left: number } {
  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 800;
  const top = Math.max(8, Math.min(rect.bottom + 4, vh - menuHeight - 8));
  const left = Math.max(8, Math.min(rect.left, vw - menuWidth - 8));
  return { top, left };
}

function clampSidePopoverPosition(
  rect: DOMRect,
  menuWidth: number,
  menuHeight: number,
  offsetY = 0,
): { top: number; left: number } {
  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 800;
  const preferredLeft = rect.right + 8;
  const left =
    preferredLeft + menuWidth + 8 <= vw
      ? preferredLeft
      : Math.max(8, Math.min(rect.left, vw - menuWidth - 8));
  const top = Math.max(8, Math.min(rect.top + offsetY, vh - menuHeight - 8));
  return { top, left };
}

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

function formatUpdatedTimestamp(ms: number | null | undefined): string {
  if (!ms) return "Updated recently";
  const formatted = new Date(ms).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
  return `Updated ${formatted}`;
}

function stringList(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === "string");
}

export default function LeftSidebar({
  activePage = "new-conversation",
  onNavigate,
  onCreateWorkspace,
  onCreateProject,
  activeConversationId = null,
  onSelectConversation,
  onNewConversation,
  onDeleteConversation,
  onSplitConversation,
  onProjectDeleted,
}: LeftSidebarProps) {
  const { openSettings } = useAppShell();
  const ctx = useHub();
  const { available } = ctx;
  const { workspaces, workspace, projects, project, setWorkspace, setProject } = useHubWorkspace();
  const [menuAnchor, setMenuAnchor] = useState<ProjectMenuAnchor | null>(null);
  const [chatMenuAnchor, setChatMenuAnchor] = useState<ChatMenuAnchor | null>(null);
  const [hoverPreview, setHoverPreview] = useState<ChatHoverPreview | null>(null);
  const [workspaceAnchor, setWorkspaceAnchor] = useState<WorkspacePickerAnchor | null>(null);
  const [collapsedId, setCollapsedId] = useState<string | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [busyConversationId, setBusyConversationId] = useState<string | null>(null);
  const [pinnedIdsOverride, setPinnedIdsOverride] = useState<string[] | null>(null);
  const [unreadIdsOverride, setUnreadIdsOverride] = useState<string[] | null>(null);
  const [pinnedProjectOverride, setPinnedProjectOverride] = useState<string | null | undefined>(undefined);

  const auditQuery = useHubQuery("auditCount", () => hub.auditList({}, 1, 0), { enabled: available });
  const conversationsQuery = useHubQuery(
    `conversations:${project?.id ?? "none"}`,
    () => hub.conversationList(project?.id ?? ""),
    { enabled: available && Boolean(project?.id) },
  );
  const pinnedSettingQuery = useHubQuery(
    `settings:computer:null:${KEY_PINNED_CONVERSATIONS}`,
    () => hub.settingsGet("computer", null, KEY_PINNED_CONVERSATIONS),
    { enabled: available },
  );
  const unreadSettingQuery = useHubQuery(
    `settings:computer:null:${KEY_UNREAD_CONVERSATIONS}`,
    () => hub.settingsGet("computer", null, KEY_UNREAD_CONVERSATIONS),
    { enabled: available },
  );
  const pinnedProjectQuery = useHubQuery(
    `settings:computer:null:${KEY_PINNED_PROJECT}`,
    () => hub.settingsGet("computer", null, KEY_PINNED_PROJECT),
    { enabled: available },
  );

  const pinnedConversationIds = useMemo(
    () => pinnedIdsOverride ?? stringList(pinnedSettingQuery.data),
    [pinnedIdsOverride, pinnedSettingQuery.data],
  );
  const unreadConversationIds = useMemo(
    () => unreadIdsOverride ?? stringList(unreadSettingQuery.data),
    [unreadIdsOverride, unreadSettingQuery.data],
  );
  const pinnedProjectId =
    pinnedProjectOverride !== undefined
      ? pinnedProjectOverride
      : typeof pinnedProjectQuery.data === "string"
        ? pinnedProjectQuery.data
        : null;

  const sortedProjects = useMemo(() => {
    if (!pinnedProjectId) return projects;
    return [...projects].sort((a, b) => {
      if (a.id === pinnedProjectId && b.id !== pinnedProjectId) return -1;
      if (b.id === pinnedProjectId && a.id !== pinnedProjectId) return 1;
      return 0;
    });
  }, [projects, pinnedProjectId]);

  const conversations = useMemo(() => {
    const raw = conversationsQuery.data ?? [];
    if (pinnedConversationIds.length === 0) return raw;
    const pinnedSet = new Set(pinnedConversationIds);
    return [...raw].sort((a, b) => {
      const aPinned = pinnedSet.has(a.id);
      const bPinned = pinnedSet.has(b.id);
      if (aPinned && !bPinned) return -1;
      if (bPinned && !aPinned) return 1;
      return 0;
    });
  }, [conversationsQuery.data, pinnedConversationIds]);

  const expandedId = project && collapsedId !== project.id ? project.id : null;
  const menuOpen = menuAnchor !== null;
  const chatMenuOpen = chatMenuAnchor !== null;
  const workspacePickerOpen = workspaceAnchor !== null;

  useEffect(() => {
    if (!menuOpen && !chatMenuOpen && !workspacePickerOpen) return;
    const close = () => {
      setMenuAnchor(null);
      setChatMenuAnchor(null);
      setWorkspaceAnchor(null);
    };
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target?.closest(
          ".project-menu, .chat-menu, .workspace-picker, [data-project-menu-trigger], [data-chat-menu-trigger], [data-workspace-picker-trigger]",
        )
      ) {
        return;
      }
      close();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", close);
    };
  }, [menuOpen, chatMenuOpen, workspacePickerOpen]);

  const savePinnedConversations = async (next: string[]) => {
    setPinnedIdsOverride(next);
    await hub.settingsSet("computer", null, KEY_PINNED_CONVERSATIONS, next).catch(() => {});
  };

  const saveUnreadConversations = async (next: string[]) => {
    setUnreadIdsOverride(next);
    await hub.settingsSet("computer", null, KEY_UNREAD_CONVERSATIONS, next).catch(() => {});
  };

  const savePinnedProject = async (next: string | null) => {
    setPinnedProjectOverride(next);
    await hub.settingsSet("computer", null, KEY_PINNED_PROJECT, next).catch(() => {});
  };

  const openProjectMenu = (targetProjectId: string, event: MouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    setWorkspaceAnchor(null);
    setChatMenuAnchor(null);
    setHoverPreview(null);
    if (menuAnchor?.projectId === targetProjectId) {
      setMenuAnchor(null);
      return;
    }
    const rect = event.currentTarget.getBoundingClientRect();
    const pos = clampMenuPosition(rect, 232, 224);
    setMenuAnchor({ projectId: targetProjectId, ...pos });
  };

  const openChatMenu = (
    targetConversationId: string,
    targetProjectId: string,
    event: MouseEvent<HTMLButtonElement>,
  ) => {
    event.stopPropagation();
    setMenuAnchor(null);
    setWorkspaceAnchor(null);
    setHoverPreview(null);
    if (chatMenuAnchor?.conversationId === targetConversationId) {
      setChatMenuAnchor(null);
      return;
    }
    const rowRect =
      event.currentTarget.closest(".session-row")?.getBoundingClientRect() ??
      event.currentTarget.getBoundingClientRect();
    const pos = clampSidePopoverPosition(rowRect, 232, 344, -180);
    setChatMenuAnchor({ conversationId: targetConversationId, projectId: targetProjectId, ...pos });
  };

  const toggleWorkspacePicker = (event: MouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    setMenuAnchor(null);
    setChatMenuAnchor(null);
    setHoverPreview(null);
    if (workspaceAnchor) {
      setWorkspaceAnchor(null);
      return;
    }
    const rect = event.currentTarget.getBoundingClientRect();
    const pos = clampMenuPosition(rect, 220, 200);
    setWorkspaceAnchor(pos);
  };

  const handleProjectAction = async (action: ProjectMenuAction) => {
    const targetId = menuAnchor?.projectId ?? project?.id ?? null;
    const targetProject = projects.find((item) => item.id === targetId) ?? project;
    setMenuAnchor(null);
    if (!targetProject) return;
    if (action === "pin") {
      await savePinnedProject(pinnedProjectId === targetProject.id ? null : targetProject.id);
    } else if (action === "copy") {
      await navigator.clipboard?.writeText(targetProject.name).catch(() => {});
    } else if (action === "settings") {
      if (targetProject.id !== project?.id) setProject(targetProject.id);
      openSettings("workspace");
    } else if (action === "explorer") {
      await hub.projectReveal(targetProject.id).catch(() => {});
    } else if (action === "delete") {
      try {
        await hub.projectDelete(targetProject.id);
        const remaining = projects.filter((item) => item.id !== targetProject.id);
        if (workspace) {
          await ctx.loadQuery(`projects:${workspace.id}`, () => hub.projectList(workspace.id));
        }
        ctx.invalidate(["projects", "conversations", "conversationMessages", "gitRepoStatus", "gitRepoBranches"]);
        if (project?.id === targetProject.id) {
          setProject(remaining[0]?.id ?? null);
          onProjectDeleted?.(targetProject.id);
          if (remaining.length === 0) onNavigate?.("new-conversation");
        }
      } catch {
        // Error surfaces via Hub state if the delete call fails.
      }
    }
  };

  const refreshConversations = async (targetProjectId: string) => {
    await ctx.loadQuery(`conversations:${targetProjectId}`, () => hub.conversationList(targetProjectId));
    ctx.invalidate(["conversations", "conversationMessages"]);
  };

  const handleArchiveConversation = async (
    conversationId: string,
    targetProjectId: string,
    event?: MouseEvent<HTMLButtonElement>,
  ) => {
    event?.stopPropagation();
    if (busyConversationId === conversationId) return;
    setHoverPreview(null);
    setBusyConversationId(conversationId);
    try {
      const remaining = conversations.filter((item) => item.id !== conversationId);
      await hub.conversationArchive(conversationId);
      await refreshConversations(targetProjectId);
      onDeleteConversation?.(conversationId, remaining[0]?.id ?? null);
    } finally {
      setBusyConversationId(null);
    }
  };

  const handleDeleteConversation = async (conversationId: string, targetProjectId: string) => {
    if (busyConversationId === conversationId) return;
    setHoverPreview(null);
    setBusyConversationId(conversationId);
    try {
      const remaining = conversations.filter((item) => item.id !== conversationId);
      await hub.conversationDelete(conversationId);
      await refreshConversations(targetProjectId);
      onDeleteConversation?.(conversationId, remaining[0]?.id ?? null);
    } finally {
      setBusyConversationId(null);
    }
  };

  const commitRename = async (conversationId: string, currentTitle: string, targetProjectId: string) => {
    const trimmed = renameDraft.trim();
    setRenamingId(null);
    setRenameDraft("");
    if (!trimmed || trimmed === currentTitle) return;
    setBusyConversationId(conversationId);
    try {
      await hub.conversationRename(conversationId, trimmed);
      await refreshConversations(targetProjectId);
    } finally {
      setBusyConversationId(null);
    }
  };

  const handleChatAction = async (action: ChatMenuAction) => {
    const anchor = chatMenuAnchor;
    setChatMenuAnchor(null);
    setHoverPreview(null);
    if (!anchor) return;
    const target = conversations.find((item) => item.id === anchor.conversationId);
    if (!target) return;
    const label = target.title || "Chat";

    if (action === "rename") {
      setRenamingId(target.id);
      setRenameDraft(label);
    } else if (action === "pin-chat") {
      const exists = pinnedConversationIds.includes(target.id);
      const next = exists
        ? pinnedConversationIds.filter((id) => id !== target.id)
        : [target.id, ...pinnedConversationIds];
      await savePinnedConversations(next);
    } else if (action === "pin-project") {
      await savePinnedProject(pinnedProjectId === anchor.projectId ? null : anchor.projectId);
    } else if (action === "toggle-unread") {
      const exists = unreadConversationIds.includes(target.id);
      const next = exists
        ? unreadConversationIds.filter((id) => id !== target.id)
        : [...unreadConversationIds, target.id];
      await saveUnreadConversations(next);
    } else if (action === "copy-title") {
      await navigator.clipboard?.writeText(label).catch(() => {});
    } else if (action === "copy-id") {
      await navigator.clipboard?.writeText(target.id).catch(() => {});
    } else if (action === "copy-transcript") {
      try {
        const messages = await hub.conversationMessages(target.id);
        const transcript = messages
          .map((msg) => `${msg.sender_name}: ${msg.body}`)
          .join("\n\n");
        await navigator.clipboard?.writeText(transcript || label).catch(() => {});
      } catch {
        await navigator.clipboard?.writeText(label).catch(() => {});
      }
    } else if (action === "fork") {
      setBusyConversationId(target.id);
      try {
        const forked = await hub.conversationFork(target.id);
        await refreshConversations(anchor.projectId);
        setProject(anchor.projectId);
        onSelectConversation?.(forked.id);
        onNavigate?.("chat");
      } finally {
        setBusyConversationId(null);
      }
    } else if (action === "fork-clean") {
      setBusyConversationId(target.id);
      try {
        const created = await hub.conversationCreate(anchor.projectId, "group_chat", `${label} (Copy)`);
        await refreshConversations(anchor.projectId);
        setProject(anchor.projectId);
        onSelectConversation?.(created.id);
        onNavigate?.("chat");
      } finally {
        setBusyConversationId(null);
      }
    } else if (action === "split-side-question") {
      setProject(anchor.projectId);
      onSelectConversation?.(target.id);
      onNavigate?.("chat");
      onSplitConversation?.(target.id, "side-question");
    } else if (action === "split-review") {
      setProject(anchor.projectId);
      onSelectConversation?.(target.id);
      onNavigate?.("chat");
      onSplitConversation?.(target.id, "review");
    } else if (action === "archive") {
      await handleArchiveConversation(target.id, anchor.projectId);
    } else if (action === "delete") {
      await handleDeleteConversation(target.id, anchor.projectId);
    }
  };

  const toggleProject = (id: string) => {
    if (project?.id === id) {
      if (collapsedId === id) {
        setCollapsedId(null);
        if (conversations.length > 0) {
          onSelectConversation?.(conversations[0].id);
          onNavigate?.("chat");
        } else {
          onNewConversation?.(id);
        }
      } else {
        setCollapsedId(id);
      }
      return;
    }
    setProject(id);
    setCollapsedId(null);
    onNavigate?.("chat");
  };

  const portalHost = typeof document !== "undefined" ? document.body : null;
  const activeChatMenuTarget = chatMenuAnchor
    ? conversations.find((item) => item.id === chatMenuAnchor.conversationId) ?? null
    : null;

  return (
    <aside className="sidebar-left" aria-label="Workspace navigation">
      <ScrollArea
        className="sidebar-left__scroll"
        onScroll={() => {
          if (menuOpen) setMenuAnchor(null);
          if (chatMenuOpen) setChatMenuAnchor(null);
          if (hoverPreview) setHoverPreview(null);
        }}
      >
        <div className="sidebar-left__content">
          <nav className="sidebar-nav" aria-label="Primary">
            {PRIMARY.map((item) => (
              <NavItem
                key={item.id}
                icon={item.icon}
                label={item.label}
                active={activePage === item.id}
                count={item.id === "audit" ? auditQuery.data?.total : undefined}
                onClick={() => {
                  if (item.id === "new-conversation" && onNewConversation) {
                    onNewConversation();
                  } else {
                    onNavigate?.(item.id);
                  }
                }}
              />
            ))}
          </nav>
          <section className="sidebar-projects" aria-label="Projects">
            <div className="projects-head">
              <span className="projects-head__title">Projects</span>
              <span className="projects-head__actions">
                {onCreateProject ? (
                  <IconButton
                    icon="plus"
                    label="New project"
                    size={24}
                    iconSize={14}
                    className="projects-head__action"
                    onClick={onCreateProject}
                  />
                ) : null}
                <IconButton
                  icon="adjustments"
                  label="Choose workspace"
                  size={24}
                  iconSize={14}
                  className="projects-head__action"
                  data-workspace-picker-trigger
                  onClick={toggleWorkspacePicker}
                />
              </span>
            </div>
            {sortedProjects.map((item) => {
              const active = item.id === project?.id;
              const expanded = item.id === expandedId;
              const isMenuTarget = menuAnchor?.projectId === item.id;
              return (
                <div key={item.id} className="project-group">
                  <div className={`project-row${active ? " project-row--active" : ""}${isMenuTarget ? " is-menu-open" : ""}`}>
                    <button
                      type="button"
                      className="project-row__select"
                      aria-pressed={active}
                      aria-expanded={expanded}
                      onClick={() => toggleProject(item.id)}
                    >
                      <span className="project-row__icon">
                        <TablerIcon name={active || expanded ? "folder-filled" : "folder"} size={15} />
                      </span>
                      <span className="project-row__label">{item.name}</span>
                      {pinnedProjectId === item.id ? (
                        <TablerIcon name="pin" size={11} className="project-row__pin" />
                      ) : null}
                    </button>
                    <span className="project-row__actions">
                      <IconButton
                        icon="dots-vertical"
                        label={`Project actions for ${item.name}`}
                        size={24}
                        iconSize={15}
                        radius="pill"
                        className="project-row__menu-btn"
                        aria-haspopup="menu"
                        aria-expanded={isMenuTarget}
                        data-project-menu-trigger
                        onClick={(event) => openProjectMenu(item.id, event)}
                      />
                      <IconButton
                        icon="plus"
                        label="New chat"
                        size={24}
                        iconSize={15}
                        radius="pill"
                        onClick={(event) => {
                          event.stopPropagation();
                          if (!active) setProject(item.id);
                          if (onNewConversation) onNewConversation(item.id);
                          else onNavigate?.("new-conversation");
                        }}
                      />
                    </span>
                  </div>
                  {expanded ? (
                    conversations.length > 0 ? (
                      conversations.map((conversation) => {
                        const selected = active && activeConversationId === conversation.id;
                        const isChatMenuOpen = chatMenuAnchor?.conversationId === conversation.id;
                        const isRenaming = renamingId === conversation.id;
                        const isPinned = pinnedConversationIds.includes(conversation.id);
                        const isUnread = unreadConversationIds.includes(conversation.id);
                        const label = conversation.title || "Chat";
                        return (
                          <div
                            key={conversation.id}
                            className={`session-row${selected && activePage === "chat" ? " session-row--active" : ""}${isChatMenuOpen ? " is-menu-open" : ""}${isUnread ? " session-row--unread" : ""}`}
                            onMouseEnter={(event) => {
                              if (isRenaming || chatMenuOpen || menuOpen || workspacePickerOpen) return;
                              const rect = event.currentTarget.getBoundingClientRect();
                              const pos = clampSidePopoverPosition(rect, 248, 92, -6);
                              setHoverPreview({
                                conversationId: conversation.id,
                                title: label,
                                projectName: item.name,
                                updatedAt: conversation.updated_at,
                                ...pos,
                              });
                            }}
                            onMouseLeave={() => {
                              setHoverPreview((current) =>
                                current?.conversationId === conversation.id ? null : current,
                              );
                            }}
                          >
                            {isRenaming ? (
                              <form
                                className="session-row__rename"
                                onSubmit={(event) => {
                                  event.preventDefault();
                                  void commitRename(conversation.id, label, item.id);
                                }}
                              >
                                <span className="session-row__indent" aria-hidden="true" />
                                <input
                                  type="text"
                                  aria-label="Rename conversation"
                                  className="session-row__rename-input"
                                  value={renameDraft}
                                  autoFocus
                                  onChange={(event) => setRenameDraft(event.target.value)}
                                  onKeyDown={(event) => {
                                    if (event.key === "Escape") {
                                      setRenamingId(null);
                                      setRenameDraft("");
                                    }
                                  }}
                                  onBlur={() => void commitRename(conversation.id, label, item.id)}
                                />
                              </form>
                            ) : (
                              <>
                                <button
                                  type="button"
                                  className="session-row__select"
                                  aria-current={selected && activePage === "chat" ? "page" : undefined}
                                  onClick={() => {
                                    setHoverPreview(null);
                                    if (isUnread) {
                                      void saveUnreadConversations(
                                        unreadConversationIds.filter((id) => id !== conversation.id),
                                      );
                                    }
                                    setProject(item.id);
                                    onSelectConversation?.(conversation.id);
                                    onNavigate?.("chat");
                                  }}
                                >
                                  <span className="session-row__indent" aria-hidden="true">
                                    {isUnread ? <span className="session-row__unread-dot" /> : null}
                                  </span>
                                  <span className="session-row__label">{label}</span>
                                  {isPinned ? (
                                    <TablerIcon name="pin" size={11} className="session-row__pin" />
                                  ) : null}
                                  <span className="session-row__spacer" />
                                  <span className="session-row__time">{relativeTime(conversation.updated_at)}</span>
                                </button>
                                <span className="session-row__actions">
                                  <IconButton
                                    icon="archive"
                                    label={`Archive ${label}`}
                                    size={22}
                                    iconSize={14}
                                    radius="pill"
                                    className="session-row__action-btn"
                                    disabled={busyConversationId === conversation.id}
                                    onClick={(event) => void handleArchiveConversation(conversation.id, item.id, event)}
                                  />
                                  <IconButton
                                    icon="dots-vertical"
                                    label={`Conversation actions for ${label}`}
                                    size={22}
                                    iconSize={14}
                                    radius="pill"
                                    className={`session-row__action-btn session-row__more-btn${isChatMenuOpen ? " is-open" : ""}`}
                                    aria-haspopup="menu"
                                    aria-expanded={isChatMenuOpen}
                                    data-chat-menu-trigger
                                    onClick={(event) => openChatMenu(conversation.id, item.id, event)}
                                  />
                                </span>
                              </>
                            )}
                          </div>
                        );
                      })
                    ) : (
                      <div className="session-row session-row--new">
                        <button
                          type="button"
                          className="session-row__select"
                          onClick={() => {
                            if (!active) setProject(item.id);
                            if (onNewConversation) onNewConversation(item.id);
                            else onNavigate?.("new-conversation");
                          }}
                        >
                          <span className="session-row__indent" aria-hidden="true">
                            <TablerIcon name="plus" size={12} />
                          </span>
                          <span className="session-row__label">New chat</span>
                        </button>
                      </div>
                    )
                  ) : null}
                </div>
              );
            })}
            {projects.length === 0 ? <p className="projects-empty">No projects yet</p> : null}
          </section>
        </div>
      </ScrollArea>
      <div className="sidebar-left__footer">
        <NavItem icon="settings" label="Settings" onClick={() => openSettings()} />
      </div>
      {portalHost && hoverPreview && !chatMenuOpen && !menuOpen && !workspacePickerOpen
        ? createPortal(
            <div
              className="chat-hover-card"
              role="tooltip"
              style={{ top: `${hoverPreview.top}px`, left: `${hoverPreview.left}px` }}
            >
              <strong className="chat-hover-card__title">{hoverPreview.title}</strong>
              <span className="chat-hover-card__meta">
                <TablerIcon name="folder" size={14} />
                <span>{hoverPreview.projectName}</span>
              </span>
              <span className="chat-hover-card__meta">
                <TablerIcon name="clock" size={14} />
                <span>{formatUpdatedTimestamp(hoverPreview.updatedAt)}</span>
              </span>
            </div>,
            portalHost,
          )
        : null}
      {portalHost && chatMenuAnchor && activeChatMenuTarget
        ? createPortal(
            <div
              className="project-menu-anchor"
              style={{ top: `${chatMenuAnchor.top}px`, left: `${chatMenuAnchor.left}px` }}
            >
              <ChatMenu
                pinned={pinnedConversationIds.includes(activeChatMenuTarget.id)}
                projectPinned={pinnedProjectId === chatMenuAnchor.projectId}
                unread={unreadConversationIds.includes(activeChatMenuTarget.id)}
                onAction={(action) => void handleChatAction(action)}
              />
            </div>,
            portalHost,
          )
        : null}
      {portalHost && menuAnchor
        ? createPortal(
            <div
              className="project-menu-anchor"
              style={{ top: `${menuAnchor.top}px`, left: `${menuAnchor.left}px` }}
            >
              <ProjectMenu onAction={(action) => void handleProjectAction(action)} />
            </div>,
            portalHost,
          )
        : null}
      {portalHost && workspaceAnchor
        ? createPortal(
            <div
              className="workspace-picker"
              role="menu"
              aria-label="Workspaces"
              style={{ top: `${workspaceAnchor.top}px`, left: `${workspaceAnchor.left}px` }}
            >
              {workspaces.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={item.id === workspace?.id}
                  onClick={() => {
                    setWorkspace(item.id);
                    setWorkspaceAnchor(null);
                  }}
                >
                  {item.name}
                </button>
              ))}
              {workspaces.length === 0 ? <span className="workspace-picker__empty">No workspaces yet</span> : null}
              {workspace && onCreateProject ? (
                <button
                  type="button"
                  className="workspace-picker__new"
                  onClick={() => {
                    setWorkspaceAnchor(null);
                    onCreateProject();
                  }}
                >
                  Add project…
                </button>
              ) : null}
              <button
                type="button"
                className="workspace-picker__new"
                onClick={() => {
                  setWorkspaceAnchor(null);
                  if (onCreateWorkspace) onCreateWorkspace();
                  else onNavigate?.("new-conversation");
                }}
              >
                New workspace
              </button>
            </div>,
            portalHost,
          )
        : null}
    </aside>
  );
}
