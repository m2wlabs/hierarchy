"use client";

import { useEffect, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import LeftSidebar, { type LeftSidebarPage } from "@/components/shell/LeftSidebar";
import RightSidebar from "@/components/shell/RightSidebar";
import Titlebar, { type TitlebarStatus } from "@/components/shell/Titlebar";
import AgentsPanel from "@/components/dashboard/AgentsPanel";
import OverviewPanel from "@/components/dashboard/OverviewPanel";
import {
  AuditPanel,
  EscalationsPanel,
  HooksPanel,
  ReviewQueuePanel,
  VaultPanel,
} from "@/components/dashboard/Phase3Panels";
import {
  HubBlockingError,
  HubErrorAlert,
  LoadingLine,
} from "@/components/dashboard/HubStates";
import { hub } from "@/lib/hub/client";
import { isBlockingHubError } from "@/lib/hub/react/errors";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

type DashboardPageKey = Exclude<LeftSidebarPage, "group-chat">;

export default function DashboardPage() {
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(true);
  const [page, setPage] = useState<DashboardPageKey>("overview");
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [showNewProject, setShowNewProject] = useState(false);

  const ctx = useHub();
  const { available } = ctx;
  const {
    workspaces,
    workspace,
    projects,
    project,
    loading,
    errorMessage,
  } = useHubWorkspace();

  const mcpQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });
  const resumeProject = useHubMutation(() => hub.projectResume(project?.id ?? ""));

  // First-run workspace creation.
  const [workspaceName, setWorkspaceName] = useState("");
  const [workspaceError, setWorkspaceError] = useState<string | null>(null);
  const createWorkspace = useHubMutation((name: string) => hub.workspaceCreate(name));

  // Project creation.
  const [projectName, setProjectName] = useState("");
  const [repoPath, setRepoPath] = useState("");
  const [baseBranch, setBaseBranch] = useState("");
  const [projectError, setProjectError] = useState<string | null>(null);
  const [pickError, setPickError] = useState<string | null>(null);
  const createProject = useHubMutation(
    (workspaceId: string, name: string, repo: string, branch?: string) =>
      hub.projectCreate(workspaceId, name, repo, branch),
  );

  useEffect(() => {
    if (typeof window === "undefined") return;
    const params = new URLSearchParams(window.location.search);
    const task = params.get("task");
    // Sync once from the external URL on mount.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    if (task) setSelectedTaskId(task);
  }, []);

  const selectTask = (id: string | null) => {
    setSelectedTaskId(id);
    if (typeof window !== "undefined") {
      const url = new URL(window.location.href);
      if (id) url.searchParams.set("task", id);
      else url.searchParams.delete("task");
      window.history.replaceState(null, "", url.toString());
    }
  };

  const blockingError =
    Object.values(ctx.queries)
      .map((entry) => entry.error)
      .find((error) => error !== null && isBlockingHubError(error.code)) ?? null;
  if (blockingError) {
    return (
      <div className="app-screen">
        <HubBlockingError error={blockingError} />
      </div>
    );
  }

  const submitWorkspace = async () => {
    setWorkspaceError(null);
    if (!workspaceName.trim()) {
      setWorkspaceError("Enter a workspace name.");
      return;
    }
    const result = await createWorkspace.run(workspaceName.trim());
    if (result) {
      setWorkspaceName("");
      ctx.setActiveWorkspaceId(result.id);
    }
  };

  const submitProject = async () => {
    setProjectError(null);
    if (!workspace) return;
    if (!projectName.trim()) {
      setProjectError("Enter a project name.");
      return;
    }
    if (!repoPath.trim()) {
      setProjectError("Choose a git repository folder.");
      return;
    }
    const result = await createProject.run(
      workspace.id,
      projectName.trim(),
      repoPath.trim(),
      baseBranch.trim() || undefined,
    );
    if (result) {
      setProjectName("");
      setRepoPath("");
      setBaseBranch("");
      setShowNewProject(false);
      ctx.setActiveProjectId(result.id);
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

  const statuses: TitlebarStatus[] = [];
  if (mcpQuery.data) {
    const mcp = mcpQuery.data;
    statuses.push({
      id: "mcp",
      label: mcp.running ? `MCP :${mcp.port ?? "?"}` : "MCP stopped",
      tone: mcp.running ? "approved" : "blocked",
    });
  }
  if (project && project.status === "paused") {
    statuses.push({
      id: "paused",
      label: project.paused_reason ? `Paused · ${project.paused_reason}` : "Paused",
      tone: "blocked",
      actionLabel: "Resume",
      onAction: () => void resumeProject.run(),
      disabled: resumeProject.pending,
    });
  }

  return (
    <div className="app-screen">
      <Titlebar
        leftOpen={leftOpen}
        rightOpen={rightOpen}
        onToggleLeft={() => setLeftOpen((open) => !open)}
        onToggleRight={() => setRightOpen((open) => !open)}
        leftLabel="Toggle left sidebar"
        rightLabel="Toggle right sidebar"
        statuses={statuses}
      />
      <div className="app-body">
        <div className="sidebar-slot sidebar-slot--left" data-open={leftOpen}>
          <LeftSidebar activePage={page} onNavigate={(next) => setPage(next)} />
        </div>
        <main
          className="app-main"
          aria-label="Dashboard workspace"
          style={{ overflowY: "auto", padding: 20 }}
        >
          {errorMessage ? (
            <Alert tone="danger" title="Could not load workspaces" text={errorMessage} />
          ) : null}
          {resumeProject.error ? <HubErrorAlert error={resumeProject.error} /> : null}

          {loading && workspaces.length === 0 && !errorMessage ? (
            <LoadingLine label="Loading workspaces…" />
          ) : null}

          {!loading && workspaces.length === 0 ? (
            <section aria-label="Create workspace" style={{ display: "grid", gap: 10, maxWidth: 480 }}>
              <EmptyState icon="stack-2" title="Create your first workspace" text="A workspace groups projects on this computer.">
                <span style={{ display: "block", marginTop: 8 }} />
              </EmptyState>
              <Input
                label="Workspace name"
                hint="Required"
                placeholder="My workspace"
                value={workspaceName}
                onChange={(event) => setWorkspaceName(event.target.value)}
              />
              {workspaceError ? <Alert tone="warning" title="Check the name" text={workspaceError} /> : null}
              {createWorkspace.error ? <HubErrorAlert error={createWorkspace.error} /> : null}
              <div>
                <Button tone="primary" disabled={createWorkspace.pending} onClick={() => void submitWorkspace()}>
                  {createWorkspace.pending ? "Creating…" : "Create workspace"}
                </Button>
              </div>
            </section>
          ) : null}

          {workspace && !project && !loading && !showNewProject ? (
            <section aria-label="Create project" style={{ display: "grid", gap: 10, maxWidth: 480 }}>
              <EmptyState icon="folder" title="Create your first project" text={`Workspace "${workspace.name}" has no projects yet.`}>
                <span style={{ display: "block", marginTop: 8 }} />
              </EmptyState>
              {projects.length === 0 ? null : (
                <div>
                  <Button tone="secondary" size="sm" onClick={() => setShowNewProject(true)}>
                    New project
                  </Button>
                </div>
              )}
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

          {workspace && !project && loading ? <LoadingLine label="Loading projects…" /> : null}

          {workspace && project ? (
            <>
              {page === "overview" ? (
                <>
                  <OverviewPanel
                    workspace={workspace}
                    project={project}
                    onSelectTask={(id) => selectTask(id)}
                    onNavigate={(next) => setPage(next)}
                  />
                  {(projects.length > 0 && showNewProject) ? (
                    <section aria-label="New project" style={{ marginTop: 24, maxWidth: 480, display: "grid", gap: 10 }}>
                      <h2 className="settings-section-label">NEW PROJECT</h2>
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
                      <div>
                        <Button tone="ghost" size="sm" onClick={() => setShowNewProject(false)}>
                          Cancel
                        </Button>
                      </div>
                    </section>
                  ) : null}
                </>
              ) : null}
              {page === "review" ? (
                <ReviewQueuePanel
                  projectId={project.id}
                  workspaceId={workspace.id}
                  onSelectTask={(id) => selectTask(id)}
                />
              ) : null}
              {page === "hooks" ? (
                <HooksPanel
                  projectId={project.id}
                  workspaceId={workspace.id}
                  selectedTaskId={selectedTaskId}
                />
              ) : null}
              {page === "vault" ? (
                <VaultPanel projectId={project.id} selectedTaskId={selectedTaskId} />
              ) : null}
              {page === "escalations" ? <EscalationsPanel /> : null}
              {page === "agents" ? <AgentsPanel /> : null}
              {page === "audit" ? <AuditPanel key={project.id} projectId={project.id} /> : null}
            </>
          ) : null}

        </main>
        <div className="sidebar-slot sidebar-slot--right" data-open={rightOpen}>
          <RightSidebar
            selectedTaskId={selectedTaskId}
            onClearSelection={() => selectTask(null)}
            onNavigate={(next) => setPage(next)}
          />
        </div>
      </div>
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
    <div style={{ display: "grid", gap: 8 }}>
      <Input
        label="Project name"
        hint="Required"
        placeholder="My project"
        value={name}
        onChange={(event) => setName(event.target.value)}
      />
      <Input
        label="Git repository folder"
        hint="Must be an existing git repository"
        placeholder="C:/code/my-project"
        value={repoPath}
        onChange={(event) => setRepoPath(event.target.value)}
      />
      <div>
        <Button tone="secondary" size="sm" onClick={onPick}>
          Choose folder
        </Button>
      </div>
      <Input
        label="Base branch"
        hint="Optional; defaults to the current branch"
        placeholder="main"
        value={baseBranch}
        onChange={(event) => setBaseBranch(event.target.value)}
      />
      {error ? <Alert tone="warning" title="Check the project" text={error} /> : null}
      {mutationError ? <HubErrorAlert error={mutationError} /> : null}
      <div>
        <Button tone="primary" disabled={pending} onClick={onSubmit}>
          {pending ? "Creating…" : "Create project"}
        </Button>
      </div>
    </div>
  );
}
