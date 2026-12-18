import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import ReviewPane from "@/components/right-pane/ReviewPane";
import { HubProvider } from "@/lib/hub/react";

class ResizeObserverMock {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver = ResizeObserverMock as unknown as typeof ResizeObserver;

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "settings_get":
        return null;
      case "workspace_list":
        return [
          {
            id: "ws-1",
            name: "Workspace One",
            description: null,
            root_path: null,
            created_at: 1,
            updated_at: 1,
            archived_at: null,
          },
        ];
      case "project_list":
        return [
          {
            id: "p1",
            workspace_id: "ws-1",
            name: "Hierarchy",
            repo_path: "C:/repo",
            base_branch: "main",
            integration_branch: "hierarchy",
            status: "active",
            paused_reason: null,
            current_plan_version_id: null,
            created_at: 1,
            updated_at: 1,
          },
        ];
      case "review_queue":
        return [];
      case "git_repo_status": {
        const scope = String(args?.scope ?? "uncommitted");
        if (scope === "branch") {
          return {
            branch: "main",
            upstream: "origin/main",
            repo_path: "C:/repo",
            scope: "branch",
            clean: false,
            total_additions: 202,
            total_deletions: 94,
            files: [
              {
                path: "components/dashboard/SessionWorkspace.tsx",
                file_name: "SessionWorkspace.tsx",
                directory: "components/dashboard",
                status: "modified",
                staged: false,
                unstaged: true,
                additions: 202,
                deletions: 94,
                is_binary: false,
              },
            ],
          };
        }
        return {
          branch: "main",
          upstream: "origin/main",
          repo_path: "C:/repo",
          scope,
          clean: false,
          total_additions: 12,
          total_deletions: 5,
          files: [
            {
              path: "components/shell/Titlebar.tsx",
              file_name: "Titlebar.tsx",
              directory: "components/shell",
              status: "modified",
              staged: false,
              unstaged: true,
              additions: 10,
              deletions: 4,
              is_binary: false,
            },
            {
              path: "notes.md",
              file_name: "notes.md",
              directory: ".",
              status: "untracked",
              staged: false,
              unstaged: true,
              additions: 2,
              deletions: 1,
              is_binary: false,
            },
          ],
        };
      }
      case "git_repo_file_diff":
        return {
          path: String(args?.path ?? ""),
          status: "modified",
          diff: "diff --git a/components/shell/Titlebar.tsx b/components/shell/Titlebar.tsx\n@@ -374,2 +374,3 @@\n+const ok = true;\n-const old = false;\n",
          truncated: false,
          is_binary: false,
        };
      case "git_repo_commit":
        return {
          commit_sha: "abc1234",
          branch: "main",
          message: String(args?.message ?? ""),
        };
      default:
        return null;
    }
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async () => () => {});
});

describe("ReviewPane (real git status)", () => {
  it("shows live uncommitted files, numbered unified diff, scope popover, and commits", async () => {
    render(
      <HubProvider available>
        <ReviewPane selectedTaskId={null} onSelectTask={() => {}} onClearSelection={() => {}} />
      </HubProvider>,
    );

    expect(await screen.findByText("Titlebar.tsx")).toBeInTheDocument();
    expect(screen.getByText("notes.md")).toBeInTheDocument();
    expect(screen.getAllByText("+12").length).toBeGreaterThan(0);
    expect(screen.getAllByText("-5").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByText("Titlebar.tsx"));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("git_repo_file_diff", {
        projectId: "p1",
        path: "components/shell/Titlebar.tsx",
        scope: "uncommitted",
      }),
    );
    expect(await screen.findByText("+const ok = true;")).toBeInTheDocument();
    expect(screen.getAllByText("374").length).toBeGreaterThan(0);

    // Open rich scope menu and switch to Branch comparison since origin/main.
    fireEvent.click(screen.getByRole("button", { name: /Uncommitted/i }));
    expect(screen.getByText("Staged index changes and working tree changes")).toBeInTheDocument();
    expect(screen.getByText("All changes since origin/main")).toBeInTheDocument();
    expect(screen.getByText("Files modified by the agent in this conversation")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("menuitemradio", { name: /All changes since origin\/main/i }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("git_repo_status", {
        projectId: "p1",
        scope: "branch",
      }),
    );
    expect(await screen.findByText("SessionWorkspace.tsx")).toBeInTheDocument();

    // Switch back to Uncommitted and commit changes.
    fireEvent.click(screen.getByRole("button", { name: /Branch main/i }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: /Staged index changes/i }));
    expect(await screen.findByText("Titlebar.tsx")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Commit" }));
    fireEvent.change(screen.getByLabelText("Commit message"), {
      target: { value: "feat: sync titlebar" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Stage all & commit" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("git_repo_commit", {
        projectId: "p1",
        message: "feat: sync titlebar",
        paths: null,
      }),
    );
    expect(await screen.findByText(/Committed abc1234 on main/)).toBeInTheDocument();
  });
});
