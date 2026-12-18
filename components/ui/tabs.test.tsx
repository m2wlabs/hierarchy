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

import Tabs from "@/components/ui/Tabs";
import SettingsModal from "@/components/settings/SettingsModal";
import OpenFilePane from "@/components/right-pane/OpenFilePane";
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
    if (command === "settings_get") return null;
    if (command === "settings_set") return null;
    if (command === "workspace_list") return [{ id: "w1", name: "Workspace One", description: null, root_path: null, created_at: 1, updated_at: 1, archived_at: null }];
    if (command === "project_list") return [{ id: "p1", workspace_id: "w1", name: "Demo", repo_path: "C:/repo", base_branch: "main", integration_branch: "hierarchy", status: "active", paused_reason: null, current_plan_version_id: null, created_at: 1, updated_at: 1 }];
    if (command === "agent_list") return [];
    if (command === "task_list") return [];
    if (command === "mcp_status") return { running: true, port: 62549, url: "http://127.0.0.1:62549", error: null };
    if (command === "review_policy_get") return { min_tier: "leader", allowed_agent_ids: null, pinned_agent_id: null, required_capabilities: [], require_human_approval: false, approvals_required: 1 };
    if (command === "project_files_list") return [{ rel_path: "README.md", name: "README.md", directory: ".", size_bytes: 18 }];
    if (command === "project_file_read" && args?.relPath === "README.md") {
      return { rel_path: "README.md", size_bytes: 18, line_count: 2, is_binary: false, content: "# Hierarchy\nReady" };
    }
    return null;
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async () => () => {});
});

describe("Tabs (Aurer 1:1)", () => {
  it("supports clicking, keyboard navigation, and optional counts", () => {
    const onChange = vi.fn();
    render(
      <Tabs
        items={[{ label: "Preview" }, { label: "Raw", count: 42 }, { label: "Diff" }]}
        onChange={onChange}
        ariaLabel="Mode"
      />,
    );

    const preview = screen.getByRole("tab", { name: "Preview" });
    const raw = screen.getByRole("tab", { name: /Raw/ });
    const diff = screen.getByRole("tab", { name: "Diff" });

    expect(preview).toHaveAttribute("aria-selected", "true");
    expect(preview).toHaveAttribute("tabindex", "0");
    expect(raw).toHaveAttribute("tabindex", "-1");
    expect(screen.getByText("42")).toBeInTheDocument();

    fireEvent.keyDown(preview, { key: "ArrowRight" });
    expect(raw).toHaveAttribute("aria-selected", "true");
    expect(onChange).toHaveBeenLastCalledWith(1);

    fireEvent.keyDown(raw, { key: "End" });
    expect(diff).toHaveAttribute("aria-selected", "true");
    expect(onChange).toHaveBeenLastCalledWith(2);

    fireEvent.keyDown(diff, { key: "Home" });
    expect(preview).toHaveAttribute("aria-selected", "true");
  });
});

describe("SettingsModal + Hierarchy Builder", () => {
  it("switches real Settings tabs and persists Hierarchy changes to Hub", async () => {
    render(
      <HubProvider available>
        <SettingsModal screen="hierarchy" onSelectScreen={() => {}} onClose={() => {}} />
      </HubProvider>,
    );

    await waitFor(() => expect(screen.getAllByText("Standard Engineering").length).toBeGreaterThan(0));

    // Switch to Agent Roster tab via real Tabs component
    fireEvent.click(screen.getByRole("tab", { name: "Agent Roster" }));
    expect(screen.getByText("AGENT NAME SET")).toBeInTheDocument();

    // Switch name set to Philosophers and confirm settings_set call
    fireEvent.click(screen.getByRole("tab", { name: "Philosophers" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "settings_set",
        expect.objectContaining({ key: "hierarchy.profile" }),
      ),
    );
  });
});

describe("OpenFilePane (real repo explorer)", () => {
  it("lists repository files and switches between Preview and Raw", async () => {
    render(
      <HubProvider available>
        <OpenFilePane selectedTaskId={null} />
      </HubProvider>,
    );

    await waitFor(() => expect(screen.getByText(/# Hierarchy/)).toBeInTheDocument());
    fireEvent.click(screen.getByRole("tab", { name: "Raw" }));
    expect(screen.getByText("# Hierarchy")).toBeInTheDocument();
  });
});
