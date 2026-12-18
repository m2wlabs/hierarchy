"use client";

import { useEffect, useMemo } from "react";

import type { ProjectDto } from "../bindings/ProjectDto";
import type { WorkspaceDto } from "../bindings/WorkspaceDto";
import { hub } from "../client";
import { useHub, useHubQuery } from "./index";

export type HubWorkspaceState = {
  available: boolean;
  workspaces: WorkspaceDto[];
  workspace: WorkspaceDto | null;
  projects: ProjectDto[];
  project: ProjectDto | null;
  loading: boolean;
  errorMessage: string | null;
  setWorkspace: (id: string | null) => void;
  setProject: (id: string | null) => void;
  refresh: () => void;
};

/** Active workspace/project selection backed by the Hub settings store. */
export function useHubWorkspace(): HubWorkspaceState {
  const ctx = useHub();
  const workspacesQuery = useHubQuery("workspaces", () => hub.workspaceList(false), {
    enabled: ctx.available,
  });
  const workspaces = useMemo(() => workspacesQuery.data ?? [], [workspacesQuery.data]);

  const workspace =
    workspaces.find((item) => item.id === ctx.activeWorkspaceId) ?? workspaces[0] ?? null;

  useEffect(() => {
    if (
      ctx.available &&
      ctx.prefsLoaded &&
      workspace &&
      workspace.id !== ctx.activeWorkspaceId
    ) {
      ctx.setActiveWorkspaceId(workspace.id);
    }
  }, [ctx, workspace]);

  const projectsQuery = useHubQuery(
    `projects:${workspace?.id ?? "none"}`,
    () => (workspace ? hub.projectList(workspace.id) : Promise.resolve([])),
    { enabled: ctx.available && workspace !== null },
  );
  const projects = useMemo(() => projectsQuery.data ?? [], [projectsQuery.data]);
  const project =
    projects.find((item) => item.id === ctx.activeProjectId) ?? projects[0] ?? null;

  useEffect(() => {
    if (ctx.available && ctx.prefsLoaded && project && project.id !== ctx.activeProjectId) {
      ctx.setActiveProjectId(project.id);
    }
  }, [ctx, project]);

  const error = workspacesQuery.error ?? projectsQuery.error;

  return {
    available: ctx.available,
    workspaces,
    workspace,
    projects,
    project,
    loading: workspacesQuery.loading || projectsQuery.loading,
    errorMessage: error ? error.message : null,
    setWorkspace: ctx.setActiveWorkspaceId,
    setProject: ctx.setActiveProjectId,
    refresh: ctx.refreshAll,
  };
}
