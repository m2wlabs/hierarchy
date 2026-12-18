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
import DashboardPage from "@/components/dashboard/DashboardPage";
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

    await waitFor(() => expect(screen.getAllByText("Demo Project").length).toBeGreaterThan(0));

    const primary = container.querySelectorAll(".sidebar-nav .h-nav-item");
    expect(primary).toHaveLength(4);
    expect(screen.getByText("New Conversation")).toBeInTheDocument();
    expect(screen.getByText("Architecture")).toBeInTheDocument();
    expect(screen.getByText("Memory")).toBeInTheDocument();
    expect(screen.getByText("Audit Log")).toBeInTheDocument();
    expect(screen.queryByText("Overview")).not.toBeInTheDocument();
    expect(screen.queryByText("Group Chat")).not.toBeInTheDocument();
    expect(screen.getByText("New chat")).toBeInTheDocument();
    expect(screen.getByText("Settings")).toBeInTheDocument();
  });

  it("collapses and expands the active project session row", async () => {
    render(
      <HubProvider available>
        <LeftSidebar activePage="chat" />
      </HubProvider>,
    );

    const projectButton = await screen.findByRole("button", { name: "Demo Project" });
    expect(screen.getByText("New chat")).toBeInTheDocument();

    fireEvent.click(projectButton);
    expect(screen.queryByText("New chat")).not.toBeInTheDocument();

    fireEvent.click(projectButton);
    expect(screen.getByText("New chat")).toBeInTheDocument();
  });

  it("shows hover preview, chat 3-dots menu actions (rename, archive, delete), and portaled project menu", async () => {
    let projectsList = [PROJECT];
    let convList = [
      {
        id: "c1",
        project_id: "p1",
        title: "Casual Greeting",
        kind: "group_chat",
        task_id: null,
        status: "active",
        created_at: 1,
        updated_at: Date.now(),
      },
      {
        id: "c2",
        project_id: "p1",
        title: "Optimizing AI Workflow",
        kind: "group_chat",
        task_id: null,
        status: "active",
        created_at: 2,
        updated_at: Date.now(),
      },
    ];
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "settings_get") return null;
      if (command === "settings_set") return null;
      if (command === "workspace_list") return [WORKSPACE];
      if (command === "project_list") return projectsList;
      if (command === "conversation_list") return convList;
      if (command === "conversation_rename") {
        convList = convList.map((item) =>
          item.id === args?.conversationId ? { ...item, title: String(args?.title ?? item.title) } : item,
        );
        return convList.find((item) => item.id === args?.conversationId) ?? null;
      }
      if (command === "conversation_archive") {
        convList = convList.filter((item) => item.id !== args?.conversationId);
        return null;
      }
      if (command === "conversation_delete") {
        convList = convList.filter((item) => item.id !== args?.conversationId);
        return null;
      }
      if (command === "project_delete") {
        projectsList = projectsList.filter((item) => item.id !== args?.projectId);
        return null;
      }
      if (command === "audit_list") return { records: [], total: 0 };
      return null;
    });

    const { container } = render(
      <HubProvider available>
        <LeftSidebar activePage="chat" />
      </HubProvider>,
    );

    const rowLabel = await screen.findByText("Casual Greeting");
    const row = rowLabel.closest(".session-row") as HTMLElement;
    fireEvent.mouseEnter(row);
    expect(screen.getByRole("tooltip")).toHaveTextContent("Casual Greeting");
    expect(screen.getByRole("tooltip")).toHaveTextContent("Demo Project");
    fireEvent.mouseLeave(row);
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();

    // Open the 3-dots chat menu and verify all grouped items are portaled to document.body.
    fireEvent.click(screen.getByRole("button", { name: "Conversation actions for Casual Greeting" }));
    const chatMenu = screen.getByRole("menu", { name: "Conversation actions" });
    expect(chatMenu).toBeInTheDocument();
    expect(container.querySelector(".sidebar-left")?.contains(chatMenu)).toBe(false);
    expect(screen.getByRole("menuitem", { name: "Rename" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Pin This Conversation" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Pin Entire Project" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Mark Unread" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Copy" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Fork" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Split" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Archive" })).toBeInTheDocument();

    // Rename inline via chat menu.
    fireEvent.click(screen.getByRole("menuitem", { name: "Rename" }));
    const renameInput = screen.getByLabelText("Rename conversation");
    fireEvent.change(renameInput, { target: { value: "Release Prep" } });
    fireEvent.submit(renameInput.closest("form") as HTMLFormElement);
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("conversation_rename", {
        conversationId: "c1",
        title: "Release Prep",
      }),
    );
    expect(await screen.findByText("Release Prep")).toBeInTheDocument();

    // Archive via hover icon button.
    fireEvent.click(screen.getByRole("button", { name: "Archive Optimizing AI Workflow" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("conversation_archive", { conversationId: "c2" }),
    );
    await waitFor(() => expect(screen.queryByText("Optimizing AI Workflow")).not.toBeInTheDocument());

    // Delete via 3-dots chat menu.
    fireEvent.click(screen.getByRole("button", { name: "Conversation actions for Release Prep" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("conversation_delete", { conversationId: "c1" }),
    );
    await waitFor(() => expect(screen.queryByText("Release Prep")).not.toBeInTheDocument());

    // Open 3-dots project menu: portaled to document.body and Delete Project enabled.
    const dotsBtn = screen.getByRole("button", { name: "Project actions for Demo Project" });
    fireEvent.click(dotsBtn);
    const menu = screen.getByRole("menu", { name: "Project actions" });
    expect(menu).toBeInTheDocument();
    expect(container.querySelector(".sidebar-left")?.contains(menu)).toBe(false);

    const deleteItem = screen.getByRole("menuitem", { name: "Delete Project" });
    expect(deleteItem).not.toBeDisabled();
    fireEvent.click(deleteItem);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("project_delete", { projectId: "p1" }),
    );
    await waitFor(() => expect(screen.getByText("No projects yet")).toBeInTheDocument());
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

  it("hides the redundant + button when no tabs are open and keeps tabs + inside the right titlebar zone", () => {
    const { container } = render(
      <HubProvider available>
        <ShellHarness />
      </HubProvider>,
    );

    const rightZone = container.querySelector(".titlebar__right");
    const tabStrip = rightZone?.querySelector(".titlebar__tab-strip");
    const expandButton = screen.getByRole("button", { name: "Expand right pane fullscreen" });

    expect(rightZone).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open right pane launcher" })).not.toBeInTheDocument();
    expect(rightZone?.querySelector(".titlebar__right-actions")).toContainElement(expandButton);

    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    const tabList = rightZone?.querySelector(".titlebar__tabs");
    const plusButton = screen.getByRole("button", { name: "Open right pane launcher" });
    expect(tabStrip).toContainElement(tabList as HTMLElement);
    expect(tabList).toContainElement(screen.getByRole("tab", { name: "Review" }));
    expect(tabStrip?.lastElementChild).toBe(plusButton);

    fireEvent.click(screen.getByRole("button", { name: "Close Review" }));
    expect(screen.queryByRole("button", { name: "Open right pane launcher" })).not.toBeInTheDocument();
  });
});

describe("Dashboard right pane fullscreen and drag resize", () => {
  it("starts with the right sidebar closed and toggles fullscreen without affecting the left sidebar", async () => {
    const { container } = render(
      <HubProvider available>
        <DashboardPage />
      </HubProvider>,
    );

    await waitFor(() => expect(screen.getAllByText("Demo Project").length).toBeGreaterThan(0));

    expect(screen.queryByText("No model connected")).not.toBeInTheDocument();

    const appScreen = container.querySelector(".app-screen") as HTMLElement;
    expect(container.querySelector(".sidebar-slot--right")).toHaveAttribute("data-open", "false");
    expect(screen.queryByRole("button", { name: "Expand right pane fullscreen" })).not.toBeInTheDocument();
    expect(screen.queryByRole("separator", { name: "Resize right sidebar" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Toggle right pane" }));
    expect(container.querySelector(".sidebar-slot--right")).toHaveAttribute("data-open", "true");

    const expandBtn = screen.getByRole("button", { name: "Expand right pane fullscreen" });

    expect(appScreen).toHaveAttribute("data-right-fullscreen", "false");
    expect(screen.getByRole("separator", { name: "Resize right sidebar" })).toBeInTheDocument();

    fireEvent.click(expandBtn);
    expect(appScreen).toHaveAttribute("data-right-fullscreen", "true");
    expect(container.querySelector(".titlebar")).toHaveAttribute("data-right-fullscreen", "true");
    expect(container.querySelector(".sidebar-slot--left")).toHaveAttribute("data-open", "true");
    expect(screen.getByRole("button", { name: "Toggle left sidebar" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Restore right pane size" })).toBeInTheDocument();
    expect(screen.queryByRole("separator", { name: "Resize right sidebar" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Toggle left sidebar" }));
    expect(container.querySelector(".sidebar-slot--left")).toHaveAttribute("data-open", "false");
    expect(appScreen).toHaveAttribute("data-right-fullscreen", "true");

    fireEvent.keyDown(window, { key: "Escape" });
    expect(appScreen).toHaveAttribute("data-right-fullscreen", "false");
    expect(screen.getByRole("button", { name: "Expand right pane fullscreen" })).toBeInTheDocument();
    expect(screen.getByRole("separator", { name: "Resize right sidebar" })).toBeInTheDocument();
  });

  it("resizes the right sidebar by holding and dragging, keeps current width when opening pages, and resets on double-click", async () => {
    const { container } = render(
      <HubProvider available>
        <DashboardPage />
      </HubProvider>,
    );

    await waitFor(() => expect(screen.getAllByText("Demo Project").length).toBeGreaterThan(0));

    fireEvent.click(screen.getByRole("button", { name: "Toggle right pane" }));

    const appScreen = container.querySelector(".app-screen") as HTMLElement;
    const handle = screen.getByRole("separator", { name: "Resize right sidebar" });

    expect(appScreen.style.getPropertyValue("--right-slot-w")).toBe("261px");

    fireEvent.pointerDown(handle, { button: 0, clientX: 800, pointerId: 1 });
    expect(appScreen).toHaveAttribute("data-resizing", "true");

    fireEvent.pointerMove(window, { clientX: 680, pointerId: 1 });
    expect(appScreen.style.getPropertyValue("--right-slot-w")).toBe("381px");

    fireEvent.pointerUp(window, { pointerId: 1 });
    expect(appScreen).toHaveAttribute("data-resizing", "false");

    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    expect(appScreen.style.getPropertyValue("--right-slot-w")).toBe("381px");

    fireEvent.doubleClick(handle);
    expect(appScreen.style.getPropertyValue("--right-slot-w")).toBe("261px");
  });

  it("adds a second project after one is already connected and keeps it selected", async () => {
    const secondProject = {
      ...PROJECT,
      id: "p2",
      name: "Hierarchy",
      repo_path: "C:/Users/tedy/Desktop/Hierarchy",
    };
    let projectsList = [PROJECT];

    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "settings_get") return null;
      if (command === "settings_set") return null;
      if (command === "workspace_list") return [WORKSPACE];
      if (command === "project_list") return projectsList;
      if (command === "workspace_pick_folder") return "C:\\Users\\tedy\\Desktop\\Hierarchy";
      if (command === "project_create") {
        projectsList = [PROJECT, secondProject];
        return secondProject;
      }
      if (command === "git_repo_branches") {
        return { current: "main", branches: ["main"] };
      }
      if (command === "conversation_list") return [];
      if (command === "audit_list") return { records: [], total: 0 };
      if (command === "task_list") return [];
      if (command === "escalation_list") return [];
      if (command === "review_queue") return [];
      if (command === "agent_list") return [];
      if (command === "mcp_status") return { running: true, port: 1234, url: "http://127.0.0.1:1234", error: null };
      if (command === "git_repo_status") {
        return {
          branch: "main",
          upstream: "origin/main",
          repo_path: String(args?.projectId === "p2" ? secondProject.repo_path : PROJECT.repo_path),
          scope: "uncommitted",
          clean: true,
          total_additions: 0,
          total_deletions: 0,
          files: [],
        };
      }
      return null;
    });

    render(
      <HubProvider available>
        <DashboardPage />
      </HubProvider>,
    );

    await waitFor(() => expect(screen.getAllByText("Demo Project").length).toBeGreaterThan(0));

    fireEvent.click(screen.getByRole("button", { name: "New project" }));
    expect(screen.getByRole("dialog", { name: "Create project" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Choose folder" }));
    await waitFor(() =>
      expect(screen.getByPlaceholderText("My project")).toHaveValue("Hierarchy"),
    );

    fireEvent.click(screen.getByRole("button", { name: "Create project" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("project_create", {
        workspaceId: "w1",
        name: "Hierarchy",
        repoPath: "C:\\Users\\tedy\\Desktop\\Hierarchy",
        baseBranch: null,
      }),
    );

    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Create project" })).not.toBeInTheDocument());
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Hierarchy", pressed: true })).toBeInTheDocument(),
    );
  });

  it("renders a collapse toggle at the left end of the inner chat breadcrumb", async () => {
    const { container } = render(
      <HubProvider available>
        <DashboardPage initialPage="chat" />
      </HubProvider>,
    );

    const toggle = await screen.findByRole("button", { name: "Collapse session sidebar" });
    const identity = container.querySelector(".session-bar__identity");
    expect(identity?.firstElementChild).toBe(toggle);
    expect(container.querySelector(".session-inner-sidebar-slot")).toHaveAttribute("data-open", "true");

    fireEvent.click(toggle);
    expect(container.querySelector(".session-inner-sidebar-slot")).toHaveAttribute("data-open", "false");
    expect(screen.getByRole("button", { name: "Expand session sidebar" })).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(screen.getByRole("button", { name: "Expand session sidebar" }));
    expect(container.querySelector(".session-inner-sidebar-slot")).toHaveAttribute("data-open", "true");
  });

  it("leaves the chat view when deleting the last conversation and lets the user start a new chat", async () => {
    let convList = [
      {
        id: "c1",
        project_id: "p1",
        title: "Casual Greeting",
        kind: "group_chat",
        task_id: null,
        status: "active",
        created_at: 1,
        updated_at: Date.now(),
      },
    ];
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "settings_get") return null;
      if (command === "settings_set") return null;
      if (command === "workspace_list") return [WORKSPACE];
      if (command === "project_list") return [PROJECT];
      if (command === "conversation_list") return convList;
      if (command === "conversation_messages") return [];
      if (command === "conversation_delete") {
        convList = convList.filter((item) => item.id !== args?.conversationId);
        return null;
      }
      if (command === "git_repo_branches") return { current: "main", branches: ["main"] };
      if (command === "audit_list") return { records: [], total: 0 };
      if (command === "task_list") return [];
      if (command === "hooks_list") return [];
      if (command === "agent_list") return [];
      if (command === "escalation_list") return [];
      if (command === "review_queue") return [];
      return null;
    });

    render(
      <HubProvider available>
        <DashboardPage initialPage="chat" />
      </HubProvider>,
    );

    expect(await screen.findByRole("button", { name: "Conversation actions for Casual Greeting" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Conversation actions for Casual Greeting" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("conversation_delete", { conversationId: "c1" }),
    );
    await waitFor(() => expect(screen.getByLabelText("Conversation prompt")).toBeInTheDocument());
    expect(screen.queryByText("Casual Greeting")).not.toBeInTheDocument();
    expect(screen.queryByText("Group Chat")).not.toBeInTheDocument();
    expect(screen.getByText("New chat")).toBeInTheDocument();
  });
});
