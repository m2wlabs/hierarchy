import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

vi.mock("@/components/shell/AppShell", () => ({
  useAppShell: () => ({ openSettings: vi.fn(), closeSettings: vi.fn() }),
}));

import LeftSidebar from "@/components/shell/LeftSidebar";
import Titlebar, { type RightTab, type RightTabId } from "@/components/shell/Titlebar";
import RightPane from "@/components/right-pane/RightPane";
import { HubProvider } from "@/lib/hub/react";

const WORKSPACE = {
  id: "w1",
  name: "Workspace One",
  description: null,
  root_path: null,
  created_at: 1,
  updated_at: 1,
  archived_at: null,
};

const PROJECT = {
  id: "p1",
  workspace_id: "w1",
  name: "Demo Project",
  repo_path: "C:/repo",
  base_branch: "main",
  integration_branch: "hierarchy",
  status: "active",
  paused_reason: null,
  current_plan_version_id: null,
  created_at: 1,
  updated_at: Date.now(),
};

const TAB_INFO: Record<RightTabId, Pick<RightTab, "label" | "icon">> = {
  review: { label: "Review", icon: "files" },
  "open-file": { label: "Open File", icon: "file" },
  terminal: { label: "Terminal", icon: "terminal-2" },
  browser: { label: "Browser", icon: "world" },
  "side-question": { label: "Side Question", icon: "message-plus" },
  plugins: { label: "Plugins", icon: "puzzle" },
};

class ResizeObserverMock {
  observe() {}
  unobserve() {}
  disconnect() {}
}

globalThis.ResizeObserver = ResizeObserverMock as unknown as typeof ResizeObserver;

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "settings_get") return null;
    if (command === "workspace_list") return [WORKSPACE];
    if (command === "project_list") return [PROJECT];
    if (command === "audit_list") return { records: [], total: 3 };
    if (command === "task_list") return [];
    if (command === "escalation_list") return [];
    if (command === "review_queue") return [];
    if (command === "agent_list") return [];
    if (command === "mcp_status") return { running: true, port: 1234, url: "http://127.0.0.1:1234", error: null };
    return null;
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async () => () => {});
});

describe("LeftSidebar", () => {
  it("shows the four primary nav items, project sessions, and settings", async () => {
    const { container } = render(
      <HubProvider available>
        <LeftSidebar activePage="new-conversation" />
      </HubProvider>,
    );

    await waitFor(() => expect(screen.getByText("Demo Project")).toBeInTheDocument());

    const primary = container.querySelectorAll(".sidebar-nav .h-nav-item");
    expect(primary).toHaveLength(4);
    expect(screen.getByText("New Conversation")).toBeInTheDocument();
    expect(screen.getByText("Architecture")).toBeInTheDocument();
    expect(screen.getByText("Memory")).toBeInTheDocument();
    expect(screen.getByText("Audit Log")).toBeInTheDocument();
    expect(screen.queryByText("Overview")).not.toBeInTheDocument();
    expect(screen.getByText("Group Chat")).toBeInTheDocument();
    expect(screen.getByText("Settings")).toBeInTheDocument();
  });

  it("collapses and expands the active project session row", async () => {
    render(
      <HubProvider available>
        <LeftSidebar activePage="chat" />
      </HubProvider>,
    );

    const projectButton = await screen.findByRole("button", { name: "Demo Project" });
    expect(screen.getByText("Group Chat")).toBeInTheDocument();

    fireEvent.click(projectButton);
    expect(screen.queryByText("Group Chat")).not.toBeInTheDocument();

    fireEvent.click(projectButton);
    expect(screen.getByText("Group Chat")).toBeInTheDocument();
  });
});

function ShellHarness() {
  const [tabs, setTabs] = useState<RightTab[]>([]);
  const [activeTabId, setActiveTabId] = useState<RightTabId | null>(null);
  const [showLauncher, setShowLauncher] = useState(true);

  const openTab = (id: RightTabId) => {
    setTabs((items) => (items.some((item) => item.id === id) ? items : [...items, { id, ...TAB_INFO[id] }]));
    setActiveTabId(id);
    setShowLauncher(false);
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

  return (
    <div>
      <Titlebar
        tabs={tabs}
        activeTabId={activeTabId}
        showLauncher={showLauncher}
        onSelectTab={(id) => { setActiveTabId(id); setShowLauncher(false); }}
        onCloseTab={closeTab}
        onShowLauncher={() => setShowLauncher(true)}
      />
      <RightPane
        activeTabId={activeTabId}
        showLauncher={showLauncher}
        selectedTaskId={null}
        onSelectTab={openTab}
        onSelectTask={() => {}}
        onClearSelection={() => {}}
      />
    </div>
  );
}

describe("Right pane tab lifecycle", () => {
  it("replaces the launcher with a tab, restores the launcher with +, and closes tabs", async () => {
    const { container } = render(
      <HubProvider available>
        <ShellHarness />
      </HubProvider>,
    );

    expect(screen.getByLabelText("Right pane launcher")).toBeInTheDocument();
    expect(container.querySelector(".titlebar")).toHaveAttribute("data-launcher", "true");

    fireEvent.click(screen.getByRole("button", { name: "Review" }));

    expect(screen.queryByLabelText("Right pane launcher")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Review")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Review" })).toBeInTheDocument();
    expect(container.querySelector(".titlebar")).toHaveAttribute("data-pane-open", "true");

    fireEvent.click(screen.getByRole("button", { name: "Open right pane launcher" }));
    expect(screen.getByLabelText("Right pane launcher")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Review" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Close Review" }));
    expect(screen.queryByRole("tab", { name: "Review" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("Right pane launcher")).toBeInTheDocument();
  });

  it("opens the terminal pane with the light background class", async () => {
    const { container } = render(
      <HubProvider available>
        <ShellHarness />
      </HubProvider>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Terminal" }));
    expect(container.querySelector(".right-pane--terminal")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Terminal" })).toBeInTheDocument();
  });
});
