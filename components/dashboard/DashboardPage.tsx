"use client";

import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import IconButton from "@/components/ui/IconButton";
import Input from "@/components/ui/Input";
import Logo from "@/components/ui/Logo";
import Select from "@/components/ui/Select";
import LeftSidebar, { type LeftSidebarPage } from "@/components/shell/LeftSidebar";
import Titlebar, { type RightTab, type RightTabId } from "@/components/shell/Titlebar";
import RightPane from "@/components/right-pane/RightPane";
import SessionWorkspace from "@/components/dashboard/SessionWorkspace";
import AuditLogPage from "@/components/dashboard/AuditLogPage";
import MemoryPage from "@/components/dashboard/MemoryPage";
import { SessionPageHeading } from "@/components/session/SessionPrimitives";
import type { SessionSection } from "@/components/session/SessionNavigationCompact";
import { HubBlockingError, HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub, HubError } from "@/lib/hub/client";
import { isBlockingHubError } from "@/lib/hub/react/errors";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

const TAB_INFO: Record<RightTabId, Pick<RightTab, "label" | "icon">> = {
  review: { label: "Review", icon: "files" },
  "open-file": { label: "Open File", icon: "file" },
  terminal: { label: "Terminal", icon: "terminal-2" },
  browser: { label: "Browser", icon: "world" },
  "side-question": { label: "Side Question", icon: "message-plus" },
  plugins: { label: "Plugins", icon: "puzzle" },
};

const PAGE_TO_SECTION: Partial<Record<LeftSidebarPage, SessionSection>> = {
  chat: "Chat",
  tasks: "Tasks",
  law: "Law",
  evidence: "Evidence",
  hooks: "Hooks",
};

const SECTION_TO_PAGE: Record<SessionSection, LeftSidebarPage> = {
  Chat: "chat",
  Tasks: "tasks",
  Law: "law",
  Evidence: "evidence",
  Hooks: "hooks",
};

const DEFAULT_RIGHT_WIDTH = 261;
const MIN_RIGHT_WIDTH = 261;
const LEFT_SIDEBAR_WIDTH = 232;
const MIN_MAIN_WIDTH = 240;

function getRightMaxWidth(leftSidebarOpen: boolean): number {
  const viewportWidth = typeof window !== "undefined" ? window.innerWidth : 1280;
  return Math.max(
    MIN_RIGHT_WIDTH,
    viewportWidth - (leftSidebarOpen ? LEFT_SIDEBAR_WIDTH : 0) - MIN_MAIN_WIDTH,
  );
}

function toRightTab(id: RightTabId): RightTab {
  return { id, ...TAB_INFO[id] };
}

export default function DashboardPage({ initialPage = "new-conversation" }: { initialPage?: LeftSidebarPage }) {
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(false);
  const [rightFullscreen, setRightFullscreen] = useState(false);
  const [rightWidth, setRightWidth] = useState(DEFAULT_RIGHT_WIDTH);
  const [resizingRight, setResizingRight] = useState(false);
  const resizeCleanupRef = useRef<(() => void) | null>(null);
  const [showLauncher, setShowLauncher] = useState(true);
  const [tabs, setTabs] = useState<RightTab[]>([]);
  const [activeTabId, setActiveTabId] = useState<RightTabId | null>(null);
  const [page, setPage] = useState<LeftSidebarPage>(initialPage);
  const [activeConversationId, setActiveConversationId] = useState<string | null>(null);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [prompt, setPrompt] = useState("");
  const [branchChoice, setBranchChoice] = useState("");
  const [selectedModelLabel, setSelectedModelLabel] = useState("");
  const [sendingPrompt, setSendingPrompt] = useState(false);
  const [conversationError, setConversationError] = useState<HubError | null>(null);
  const ctx = useHub();
  const { available } = ctx;
  const { workspaces, workspace, projects, project, loading, errorMessage, setWorkspace, setProject } = useHubWorkspace();
  const planId = project?.current_plan_version_id ?? null;
  const planQuery = useHubQuery(`plan:${planId ?? "none"}`, () => hub.planTree(planId ?? ""), { enabled: available && planId !== null });
  const providersQuery = useHubQuery(
    `providers:${workspace?.id ?? "none"}`,
    () => hub.providerList(workspace?.id ?? ""),
    { enabled: available && Boolean(workspace?.id) },
  );
  const newConversationModels = (providersQuery.data ?? []).flatMap((provider) =>
    provider.connected && provider.enabled
      ? provider.models.map((model) => ({
          label: `${provider.display_name} · ${model.label ?? model.model_id}`,
          providerId: provider.id,
          modelId: model.model_id,
        }))
      : [],
  );
  const newConversationModelLabels = newConversationModels.map((model) => model.label);
  const effectiveModelLabel = newConversationModelLabels.includes(selectedModelLabel)
    ? selectedModelLabel
    : (newConversationModelLabels[0] ?? "No model connected");
  const selectedNewConversationModel =
    newConversationModels.find((model) => model.label === effectiveModelLabel) ?? null;
  const [workspaceName, setWorkspaceName] = useState("");
  const [workspaceError, setWorkspaceError] = useState<string | null>(null);
  const createWorkspace = useHubMutation((name: string) => hub.workspaceCreate(name));
  const [projectName, setProjectName] = useState("");
  const [repoPath, setRepoPath] = useState("");
  const [baseBranch, setBaseBranch] = useState("");
  const [projectError, setProjectError] = useState<string | null>(null);
  const [pickError, setPickError] = useState<string | null>(null);
  const [createDialog, setCreateDialog] = useState<"workspace" | "project" | null>(null);
  const createProject = useHubMutation((workspaceId: string, name: string, repo: string, branch?: string) => hub.projectCreate(workspaceId, name, repo, branch));

  useEffect(() => {
    if (typeof window === "undefined") return;
    const task = new URLSearchParams(window.location.search).get("task");
    // Sync from the native task-link query once after hydration.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    if (task) setSelectedTaskId(task);
  }, []);

  useEffect(() => () => resizeCleanupRef.current?.(), []);

  useEffect(() => {
    if (typeof window === "undefined") return;
    const clampOnViewportResize = () => {
      const maxWidth = getRightMaxWidth(leftOpen);
      setRightWidth((width) => Math.min(width, maxWidth));
    };
    window.addEventListener("resize", clampOnViewportResize);
    return () => window.removeEventListener("resize", clampOnViewportResize);
  }, [leftOpen]);

  useEffect(() => {
    if (!rightFullscreen || typeof window === "undefined") return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (document.querySelector('[role="dialog"]')) return;
      setRightFullscreen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [rightFullscreen]);

  const selectTask = (id: string | null) => {
    setSelectedTaskId(id);
    if (typeof window !== "undefined") {
      const url = new URL(window.location.href);
      if (id) url.searchParams.set("task", id); else url.searchParams.delete("task");
      window.history.replaceState(null, "", url.toString());
    }
  };

  const openTab = (id: RightTabId) => {
    setTabs((items) => (items.some((item) => item.id === id) ? items : [...items, toRightTab(id)]));
    setActiveTabId(id);
    setShowLauncher(false);
    setRightOpen(true);
  };

  const closeTab = (id: RightTabId) => {
    setTabs((items) => {
      const index = items.findIndex((item) => item.id === id);
      const next = items.filter((item) => item.id !== id);
      if (activeTabId === id) setActiveTabId(next.length ? next[Math.min(index, next.length - 1)].id : null);
      if (!next.length) setShowLauncher(true);
      return next;
    });
  };

  const blockingError = Object.values(ctx.queries).map((entry) => entry.error).find((error) => error !== null && isBlockingHubError(error.code)) ?? null;
  if (blockingError) return <div className="app-screen"><HubBlockingError error={blockingError} /></div>;

  const submitWorkspace = async () => {
    setWorkspaceError(null);
    if (!workspaceName.trim()) return setWorkspaceError("Enter a workspace name.");
    const result = await createWorkspace.run(workspaceName.trim());
    if (result) {
      setWorkspaceName("");
      setCreateDialog(null);
      ctx.setActiveWorkspaceId(result.id);
    }
  };

  const submitProject = async () => {
    setProjectError(null);
    if (!workspace) return;
    if (!projectName.trim()) return setProjectError("Enter a project name.");
    if (!repoPath.trim()) return setProjectError("Choose a git repository folder.");
    const result = await createProject.run(workspace.id, projectName.trim(), repoPath.trim(), baseBranch.trim() || undefined);
    if (result) {
      setProjectName("");
      setRepoPath("");
      setBaseBranch("");
      setCreateDialog(null);
      ctx.setActiveProjectId(result.id);
    }
  };

  const sendNewConversation = async () => {
    const text = prompt.trim();
    if (!text || !project || sendingPrompt) return;
    setConversationError(null);
    setSendingPrompt(true);
    try {
      const conversation = await hub.conversationCreate(
        project.id,
        "group_chat",
        text.slice(0, 60) || "New Conversation",
      );
      setActiveConversationId(conversation.id);
      setPrompt("");
      setPage("chat");
      await hub.chatSend(
        conversation.id,
        text,
        selectedNewConversationModel
          ? {
              providerId: selectedNewConversationModel.providerId,
              modelId: selectedNewConversationModel.modelId,
            }
          : {},
      );
    } catch (error) {
      setConversationError(HubError.from(error));
    } finally {
      setSendingPrompt(false);
    }
  };

  const pickFolder = async () => {
    setPickError(null);
    try {
      const picked = await hub.workspacePickFolder();
      if (typeof picked === "string" && picked) setRepoPath(picked);
    } catch (error) {
      setPickError(error instanceof Error ? error.message : "Could not open the folder picker.");
    }
  };

  const sessionSection = PAGE_TO_SECTION[page] ?? null;
  const activeStage = planQuery.data?.stages.find((stage) => stage.status === "active") ?? planQuery.data?.stages[0] ?? null;
  const activePhase = activeStage?.phases.find((phase) => phase.status === "active") ?? activeStage?.phases[0] ?? null;
  const stagePhase =
    sessionSection && activeStage && activePhase
      ? { stage: activeStage.name, phase: activePhase.name }
      : null;
  const branchOptions = project ? Array.from(new Set([project.integration_branch, project.base_branch].filter((value): value is string => Boolean(value)))) : [];
  const currentBranch = project?.integration_branch ?? project?.base_branch ?? "No branch";
  const branchValue = branchChoice || currentBranch;
  const paneOpen = rightOpen && (!showLauncher || tabs.length > 0);
  const launcherOnly = rightOpen && showLauncher && tabs.length === 0;
  const effectiveRightFullscreen = rightOpen && rightFullscreen;
  const rightSlotWidth = rightWidth;
  const screenStyle = { "--right-slot-w": `${rightSlotWidth}px` } as CSSProperties;

  const startResizeRight = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || !rightOpen || effectiveRightFullscreen) return;
    event.preventDefault();
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    try {
      handle.setPointerCapture?.(pointerId);
    } catch {
      // Synthetic pointer events in tests may not bind an active pointer.
    }
    const startX = event.clientX;
    const startWidth = rightSlotWidth;
    setResizingRight(true);

    const onMove = (moveEvent: PointerEvent) => {
      const maxWidth = getRightMaxWidth(leftOpen);
      const nextWidth = Math.min(
        maxWidth,
        Math.max(MIN_RIGHT_WIDTH, Math.round(startWidth + (startX - moveEvent.clientX))),
      );
      setRightWidth(nextWidth);
    };

    const finish = () => {
      setResizingRight(false);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      try {
        if (handle.hasPointerCapture?.(pointerId)) handle.releasePointerCapture(pointerId);
      } catch {
        // Ignore release errors if the handle unmounted during drag.
      }
      resizeCleanupRef.current = null;
    };

    resizeCleanupRef.current?.();
    resizeCleanupRef.current = finish;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  };

  const resetRightWidth = () => {
    setRightWidth(DEFAULT_RIGHT_WIDTH);
  };

  const onResizeKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const step = event.shiftKey ? 48 : 16;
    const maxWidth = getRightMaxWidth(leftOpen);
    let next: number | null = null;
    if (event.key === "ArrowLeft") next = Math.min(maxWidth, rightSlotWidth + step);
    else if (event.key === "ArrowRight") next = Math.max(MIN_RIGHT_WIDTH, rightSlotWidth - step);
    else if (event.key === "Home") next = MIN_RIGHT_WIDTH;
    else if (event.key === "End") next = maxWidth;
    else if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      resetRightWidth();
      return;
    }
    if (next !== null) {
      event.preventDefault();
      setRightWidth(next);
    }
  };

  return (
    <div
      className="app-screen"
      style={screenStyle}
      data-left-open={leftOpen}
      data-right-fullscreen={effectiveRightFullscreen}
      data-resizing={resizingRight}
    >
      <Titlebar
        leftOpen={leftOpen}
        rightOpen={rightOpen}
        rightFullscreen={effectiveRightFullscreen}
        onToggleLeft={() => setLeftOpen((open) => !open)}
        onToggleRight={() => {
          setRightOpen((open) => {
            if (open) setRightFullscreen(false);
            return !open;
          });
        }}
        onToggleRightFullscreen={() => {
          setRightOpen(true);
          setRightFullscreen((fullscreen) => !fullscreen);
        }}
        leftLabel="Toggle left sidebar"
        rightLabel="Toggle right pane"
        stagePhase={stagePhase}
        tabs={tabs}
        activeTabId={activeTabId}
        showLauncher={showLauncher}
        onSelectTab={(id) => {
          setActiveTabId(id);
          setShowLauncher(false);
          setRightOpen(true);
        }}
        onCloseTab={closeTab}
        onShowLauncher={() => {
          setShowLauncher(true);
          setRightOpen(true);
        }}
      />
      <div className="app-body">
        <div className="sidebar-slot sidebar-slot--left" data-open={leftOpen}>
          <LeftSidebar
            activePage={page}
            activeConversationId={activeConversationId}
            onSelectConversation={(conversationId) => setActiveConversationId(conversationId)}
            onNavigate={(next) => setPage(next)}
            onCreateWorkspace={() => {
              setWorkspaceError(null);
              setCreateDialog("workspace");
            }}
            onCreateProject={() => {
              setProjectError(null);
              setPickError(null);
              setCreateDialog("project");
            }}
          />
        </div>
        <main className={`app-main${sessionSection ? " app-main--session" : ""}`} aria-label="Hierarchy workspace">
          {errorMessage ? <Alert tone="danger" title="Could not load workspaces" text={errorMessage} /> : null}
          {loading && workspaces.length === 0 && !errorMessage ? <LoadingLine label="Loading workspaces…" /> : null}
          {!loading && workspaces.length === 0 ? (
            <section className="onboarding">
              <EmptyState icon="stack-2" title="Create your first workspace" text="A workspace groups projects on this computer." />
              <Input label="Workspace name" hint="Required" placeholder="My workspace" value={workspaceName} onChange={(event) => setWorkspaceName(event.target.value)} />
              {workspaceError ? <Alert tone="warning" title="Check the name" text={workspaceError} /> : null}
              {createWorkspace.error ? <HubErrorAlert error={createWorkspace.error} /> : null}
              <Button tone="primary" disabled={createWorkspace.pending} onClick={() => void submitWorkspace()}>{createWorkspace.pending ? "Creating…" : "Create workspace"}</Button>
            </section>
          ) : null}
          {workspace && !project && !loading ? (
            <section className="onboarding">
              <EmptyState icon="folder" title="Create your first project" text={`Workspace "${workspace.name}" has no projects yet.`} />
              <ProjectCreateForm
                name={projectName}
                setName={setProjectName}
                repoPath={repoPath}
                setRepoPath={setRepoPath}
                baseBranch={baseBranch}
                setBaseBranch={setBaseBranch}
                error={projectError ?? pickError}
                mutationError={createProject.error}
                pending={createProject.pending}
                onPick={() => void pickFolder()}
                onSubmit={() => void submitProject()}
              />
            </section>
          ) : null}
          {workspace && project && page === "new-conversation" ? (
            <section className="new-conversation">
              <div className="new-conversation__greeting">
                <Logo width={84} height={96} gradient className="new-conversation__logo" />
                <h1>Hey {workspace.name}, what should we build today?</h1>
              </div>
              <div className="new-conversation__dock">
                <div className="new-conversation__context">
                  <Select
                    size="xs"
                    options={workspaces.map((item) => item.name)}
                    value={workspace.name}
                    onChange={(name) => { const found = workspaces.find((item) => item.name === name); if (found) setWorkspace(found.id); }}
                    className="new-conversation__context-select new-conversation__context-select--host"
                  />
                  <Select
                    size="xs"
                    options={projects.map((item) => item.name)}
                    value={project.name}
                    onChange={(name) => { const found = projects.find((item) => item.name === name); if (found) setProject(found.id); }}
                    className="new-conversation__context-select new-conversation__context-select--project"
                  />
                  <Select
                    size="xs"
                    options={branchOptions.length ? branchOptions : ["No branch"]}
                    value={branchValue}
                    onChange={setBranchChoice}
                    className="new-conversation__context-select new-conversation__context-select--branch"
                  />
                  <Select
                    size="xs"
                    options={newConversationModelLabels.length ? newConversationModelLabels : ["No model connected"]}
                    value={effectiveModelLabel}
                    onChange={setSelectedModelLabel}
                    disabled={newConversationModelLabels.length === 0}
                    className="new-conversation__context-select new-conversation__context-select--model"
                  />
                  <span className="new-conversation__context-spacer" />
                </div>
                {conversationError ? <HubErrorAlert error={conversationError} /> : null}
                {providersQuery.error ? (
                  <HubErrorAlert error={providersQuery.error} onRetry={providersQuery.refresh} />
                ) : null}
                <div className="new-conversation__composer">
                  <div className="new-conversation__prompt-row">
                    <span className="new-conversation__caret" aria-hidden="true" />
                    <textarea
                      aria-label="Conversation prompt"
                      placeholder="Ask anything, @ to mention, / for actions"
                      rows={1}
                      value={prompt}
                      onChange={(event) => setPrompt(event.target.value)}
                    />
                  </div>
                  <div className="new-conversation__composer-actions">
                    <IconButton icon="plus" label="Add attachment" size={28} iconSize={15} className="new-conversation__plus" />
                    <IconButton
                      icon="arrow-up"
                      label="Send prompt"
                      size={30}
                      iconSize={15}
                      tone="solid"
                      radius="pill"
                      className="new-conversation__send"
                      disabled={!prompt.trim() || sendingPrompt}
                      onClick={() => void sendNewConversation()}
                    />
                  </div>
                </div>
              </div>
            </section>
          ) : null}
          {workspace && project && sessionSection ? (
            <SessionWorkspace
              page={sessionSection}
              onPage={(next) => setPage(SECTION_TO_PAGE[next])}
              project={project}
              workspace={workspace}
              conversationId={activeConversationId}
              onConversationCreated={(conversationId) => setActiveConversationId(conversationId)}
              externalChatError={conversationError}
              onOpenTask={(id) => { selectTask(id); openTab("review"); }}
            />
          ) : null}
          {page === "audit" ? <AuditLogPage /> : null}
          {workspace && project && page === "memory" ? <MemoryPage /> : null}
          {page === "architecture" ? (
            <section className="session-empty">
              <SessionPageHeading
                eyebrow="WORKSPACE"
                icon="sitemap"
                title="Architecture"
                description="This view is not connected to a Hub data source."
              />
              <EmptyState
                icon="sitemap"
                title="Not connected"
                text="Architecture graph data is not available from the current Hub API."
              />
            </section>
          ) : null}
        </main>
        <div className="sidebar-slot sidebar-slot--right" data-open={rightOpen} data-pane-open={paneOpen} data-launcher={launcherOnly}>
          {rightOpen && !effectiveRightFullscreen ? (
            <div
              role="separator"
              aria-orientation="vertical"
              aria-label="Resize right sidebar"
              aria-valuemin={MIN_RIGHT_WIDTH}
              aria-valuenow={Math.round(rightSlotWidth)}
              tabIndex={0}
              className="right-resize-handle"
              data-active={resizingRight}
              title="Drag to resize (double-click to reset)"
              onPointerDown={startResizeRight}
              onDoubleClick={resetRightWidth}
              onKeyDown={onResizeKeyDown}
            />
          ) : null}
          <RightPane
            activeTabId={activeTabId}
            showLauncher={showLauncher}
            selectedTaskId={selectedTaskId}
            onSelectTab={openTab}
            onSelectTask={(id) => { selectTask(id); openTab("review"); }}
            onClearSelection={() => selectTask(null)}
          />
        </div>
      </div>
      {createDialog ? (
        <div
          className="settings-overlay"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setCreateDialog(null);
          }}
        >
          <div
            className="quick-create-modal"
            role="dialog"
            aria-modal="true"
            aria-label={createDialog === "workspace" ? "Create workspace" : "Create project"}
            onMouseDown={(event) => event.stopPropagation()}
          >
            <header className="quick-create-modal__head">
              <h2>{createDialog === "workspace" ? "New workspace" : "New project"}</h2>
              <IconButton icon="x" label="Close dialog" size={24} iconSize={14} onClick={() => setCreateDialog(null)} />
            </header>
            <div className="quick-create-modal__body">
              {createDialog === "workspace" ? (
                <>
                  <Input
                    label="Workspace name"
                    hint="Required"
                    placeholder="My workspace"
                    value={workspaceName}
                    onChange={(event) => setWorkspaceName(event.target.value)}
                  />
                  {workspaceError ? <Alert tone="warning" title="Check the name" text={workspaceError} /> : null}
                  {createWorkspace.error ? <HubErrorAlert error={createWorkspace.error} /> : null}
                  <div className="settings-actions">
                    <Button tone="primary" disabled={createWorkspace.pending} onClick={() => void submitWorkspace()}>
                      {createWorkspace.pending ? "Creating…" : "Create workspace"}
                    </Button>
                    <Button tone="ghost" onClick={() => setCreateDialog(null)}>Cancel</Button>
                  </div>
                </>
              ) : (
                <ProjectCreateForm
                  name={projectName}
                  setName={setProjectName}
                  repoPath={repoPath}
                  setRepoPath={setRepoPath}
                  baseBranch={baseBranch}
                  setBaseBranch={setBaseBranch}
                  error={projectError ?? pickError}
                  mutationError={createProject.error}
                  pending={createProject.pending}
                  onPick={() => void pickFolder()}
                  onSubmit={() => void submitProject()}
                />
              )}
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function ProjectCreateForm({
  name,
  setName,
  repoPath,
  setRepoPath,
  baseBranch,
  setBaseBranch,
  error,
  mutationError,
  pending,
  onPick,
  onSubmit,
}: {
  name: string;
  setName: (value: string) => void;
  repoPath: string;
  setRepoPath: (value: string) => void;
  baseBranch: string;
  setBaseBranch: (value: string) => void;
  error: string | null;
  mutationError: ReturnType<typeof useHubMutation>["error"];
  pending: boolean;
  onPick: () => void;
  onSubmit: () => void;
}) {
  return (
    <div className="project-create-form">
      <Input label="Project name" hint="Required" placeholder="My project" value={name} onChange={(event) => setName(event.target.value)} />
      <Input label="Git repository folder" hint="Must be an existing git repository" placeholder="Choose a repository folder" value={repoPath} onChange={(event) => setRepoPath(event.target.value)} />
      <Button tone="secondary" size="sm" onClick={onPick}>Choose folder</Button>
      <Input label="Base branch" hint="Optional; defaults to the current branch" placeholder="main" value={baseBranch} onChange={(event) => setBaseBranch(event.target.value)} />
      {error ? <Alert tone="warning" title="Check the project" text={error} /> : null}
      {mutationError ? <HubErrorAlert error={mutationError} /> : null}
      <Button tone="primary" disabled={pending} onClick={onSubmit}>{pending ? "Creating…" : "Create project"}</Button>
    </div>
  );
}
