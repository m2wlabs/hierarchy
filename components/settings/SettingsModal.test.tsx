import { useState } from "react";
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

import SettingsModal from "@/components/settings/SettingsModal";
import type { SettingsScreenId } from "@/components/settings/settingsData";
import { HubProvider } from "@/lib/hub/react";

class ResizeObserverMock {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver = ResizeObserverMock as unknown as typeof ResizeObserver;

function SettingsHarness({
  initialScreen = "hierarchy",
  onClose = vi.fn(),
}: {
  initialScreen?: SettingsScreenId;
  onClose?: () => void;
}) {
  const [screenId, setScreenId] = useState<SettingsScreenId>(initialScreen);
  return (
    <HubProvider available>
      <SettingsModal screen={screenId} onSelectScreen={setScreenId} onClose={onClose} />
    </HubProvider>
  );
}

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string) => {
    switch (command) {
      case "settings_get":
        return null;
      case "settings_set":
        return null;
      case "workspace_list":
        return [
          {
            id: "w1",
            name: "Hierarchy",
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
            workspace_id: "w1",
            name: "Core",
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
      case "provider_list":
        return [];
      case "provider_cli_detect":
        return [];
      case "tier_route_list":
        return [];
      case "budget_list":
        return [];
      case "cost_meters":
        return [];
      case "price_table_list":
        return [];
      case "agent_list":
        return [];
      case "task_list":
        return [];
      case "escalation_list":
        return [];
      case "mcp_status":
        return { running: true, port: 62549, url: "http://127.0.0.1:62549", error: null };
      case "review_policy_get":
        return {
          min_tier: "leader",
          allowed_agent_ids: null,
          pinned_agent_id: null,
          required_capabilities: [],
          require_human_approval: false,
          approvals_required: 1,
        };
      default:
        return null;
    }
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async () => () => {});
});

describe("SettingsModal (Aurer 1:1 7-section parity)", () => {
  it("renders the 2 groups, 7 sections, live workspace scope chip, and minimal footer", async () => {
    const onClose = vi.fn();
    render(<SettingsHarness onClose={onClose} />);

    expect(screen.getByText("COMMAND")).toBeInTheDocument();
    expect(screen.getByText("SYSTEM")).toBeInTheDocument();

    for (const label of [
      "Hierarchy",
      "Models & Cost",
      "Governance",
      "Context & Tools",
      "Workspace",
      "Preferences",
      "Hub & About",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeInTheDocument();
    }

    await waitFor(() => expect(screen.getByText("Workspace · Hierarchy")).toBeInTheDocument());
    expect(screen.getByText("Live")).toBeInTheDocument();
    expect(screen.getByText("Changes save directly to local Hub · Audited")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("filters sections by keywords via sidebar search", () => {
    render(<SettingsHarness />);
    const search = screen.getByPlaceholderText("Search settings");

    fireEvent.change(search, { target: { value: "ollama" } });
    expect(screen.getByRole("button", { name: "Models & Cost" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Preferences" })).not.toBeInTheDocument();

    fireEvent.change(search, { target: { value: "not-a-real-setting-xyz" } });
    expect(screen.getByText("No matching settings section.")).toBeInTheDocument();
  });

  it("navigates across Models & Cost, Context & Tools, Preferences, and Hub & About tabs", async () => {
    render(<SettingsHarness />);

    fireEvent.click(screen.getByRole("button", { name: "Models & Cost" }));
    expect(screen.getByRole("heading", { name: "Models & Cost" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Providers" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Tier Routing" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Budgets & Rates" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: "Budgets & Rates" }));
    expect(screen.getByRole("tab", { name: "Price table" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Context & Tools" }));
    fireEvent.click(screen.getByRole("tab", { name: "Browser" }));
    expect(screen.getByText("IN-APP BROWSER & CDP POLICY")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Preferences" }));
    fireEvent.click(screen.getByRole("tab", { name: "Dark" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "settings_set",
        expect.objectContaining({ scope: "computer", key: "ui.theme", value: "dark" }),
      ),
    );

    fireEvent.click(screen.getByRole("tab", { name: "Shortcuts" }));
    expect(screen.getByText("Open Settings")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Hub & About" }));
    fireEvent.click(screen.getByRole("tab", { name: "About" }));
    await waitFor(() => expect(screen.getByText("Hierarchy Desktop")).toBeInTheDocument());
    expect(screen.getByText("127.0.0.1:62549")).toBeInTheDocument();
  });
});
