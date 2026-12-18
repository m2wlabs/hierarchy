import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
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

import DashboardPage from "@/components/dashboard/DashboardPage";
import MemoryPage from "@/components/dashboard/MemoryPage";
import SideQuestionPane from "@/components/right-pane/SideQuestionPane";
import TerminalPane from "@/components/right-pane/TerminalPane";
import type { MemoryDto } from "@/lib/hub/bindings/MemoryDto";
import type { MessageDto } from "@/lib/hub/bindings/MessageDto";
import type { ProviderSummaryDto } from "@/lib/hub/bindings/ProviderSummaryDto";
import { HubProvider } from "@/lib/hub/react";

const WORKSPACE = {
  id: "ws-1",
  name: "Workspace One",
  description: null,
  root_path: null,
  status: "active",
  created_at: 1,
  updated_at: 1,
  last_opened_at: null,
};

const PROJECT = {
  id: "p1",
  workspace_id: "ws-1",
  name: "Demo Project",
  slug: "demo-project",
  repo_path: "C:/repo",
  base_branch: "main",
  integration_branch: "hierarchy",
  integration_worktree_path: null,
  status: "active",
  paused_reason: null,
  current_plan_version_id: null,
  created_at: 1,
  updated_at: Date.now(),
};

const MODEL = {
  provider_id: "openai",
  model_id: "gpt-4o-mini",
  label: "GPT-4o mini",
  protocol_override: null,
  api_base_url_override: null,
  context_window: 128000,
  max_output_tokens: 16384,
  supports_vision: true,
  supports_reasoning: false,
  reasoning_efforts: [],
  supports_prompt_cache: false,
  source: "builtin",
};

const CONNECTED_PROVIDER: ProviderSummaryDto = {
  id: "openai",
  display_name: "OpenAI",
  kind: "builtin",
  protocol: "openai-responses",
  base_url: "https://api.openai.com/v1",
  auth_kinds: ["api_key"],
  connected: true,
  status: "key_set",
  credential_kind: "api_key",
  key_preview: "sk-••••4f2a",
  account_label: null,
  enabled: true,
  local_only_safe: false,
  model_count: 1,
  preset_id: null,
  presets: [],
  last_health_at: null,
  last_health_ok: null,
  last_health_msg: null,
  models: [MODEL],
};

const CONVERSATION = {
  id: "c1",
  project_id: "p1",
  title: "Build the canvas",
  kind: "group_chat",
  task_id: null,
  status: "active",
  created_at: 100,
  updated_at: 200,
};

function message(partial: Partial<MessageDto> & { id: string; body: string }): MessageDto {
  return {
    conversation_id: "c1",
    sender_kind: "human",
    sender_id: null,
    sender_name: "You",
    sender_tier: null,
    target_agent_id: null,
    workflow: {},
    attachments: [],
    model_used: null,
    tokens_in: 0,
    tokens_out: 0,
    created_at: 1_700_000_000_000,
    ...partial,
  };
}

const MEMORY_PROJECT: MemoryDto = {
  id: "m1",
  workspace_id: "ws-1",
  project_id: "p1",
  task_id: null,
  scope: "project",
  kind: "lesson",
  title: "Lockfile trap",
  body: "Run bun install before build.",
  tags: ["build", "gotcha"],
  upvotes: 2,
  reuse_count: 1,
  created_by: null,
  promoted_by: null,
  created_at: 10,
  updated_at: 10,
};

const MEMORY_GLOBAL: MemoryDto = {
  ...MEMORY_PROJECT,
  id: "m2",
  workspace_id: null,
  project_id: null,
  scope: "global",
  kind: "architectural_decision",
  title: "Global rule",
  body: "Keep secrets out of logs.",
  tags: [],
  upvotes: 1,
};

class ResizeObserverMock {
  observe() {}
  unobserve() {}
  disconnect() {}
}

globalThis.ResizeObserver = ResizeObserverMock as unknown as typeof ResizeObserver;

let handlers: Record<string, (args: Record<string, unknown>) => unknown> = {};
let eventListeners: Array<(event: { payload: unknown }) => void> = [];

function emitHubEvent(event: Record<string, unknown>) {
  for (const listener of eventListeners) listener({ payload: event });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

beforeEach(() => {
  handlers = {};
  eventListeners = [];
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown> = {}) => {
    if (handlers[command]) return handlers[command](args);
    switch (command) {
      case "settings_get":
        return null;
      case "workspace_list":
        return [WORKSPACE];
      case "project_list":
        return [PROJECT];
      case "provider_list":
        return [CONNECTED_PROVIDER];
      case "conversation_list":
        return [CONVERSATION];
      case "conversation_create":
        return { ...CONVERSATION, title: String(args.title ?? "Build the canvas") };
      case "conversation_messages":
        return [];
      case "audio_list":
      case "agent_list":
      case "task_list":
      case "escalation_list":
      case "review_queue":
        return [];
      case "plan_tree":
        return null;
      case "mcp_status":
        return { running: true, port: 1234, url: "http://127.0.0.1:1234", error: null };
      case "memory_list":
      case "memory_search":
        return [MEMORY_PROJECT, MEMORY_GLOBAL];
      case "memory_create":
        return { ...MEMORY_PROJECT, id: "m3", ...(args.input as object) };
      case "memory_upvote":
        return { ...MEMORY_PROJECT, upvotes: 3 };
      case "memory_promote":
        return { ...MEMORY_PROJECT, scope: "workspace", project_id: null };
      case "chat_side_question_promote":
        return message({ id: String(args.messageId), body: "Promoted answer" });
      default:
        return null;
    }
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async (channel: string, callback: (event: { payload: unknown }) => void) => {
    if (channel === "hub://event") eventListeners.push(callback);
    return () => {};
  });
});

function renderWithHub(node: ReactNode) {
  return render(<HubProvider available>{node}</HubProvider>);
}

describe("Track B live conversations", () => {
  it("New Conversation creates a real project conversation, sends the prompt and opens live chat", async () => {
    handlers.chat_send = () => ({
      sent: message({ id: "msg-human", body: "Build the canvas" }),
      reply: message({
        id: "msg-agent",
        conversation_id: "c1",
        sender_kind: "agent",
        sender_name: "leader-1",
        sender_tier: "leader",
        body: "Reply text",
        model_used: "gpt-4o-mini",
      }),
    });
    handlers.conversation_messages = () => [
      message({ id: "msg-human", body: "Build the canvas" }),
      message({
        id: "msg-agent",
        sender_kind: "agent",
        sender_name: "leader-1",
        sender_tier: "leader",
        body: "Reply text",
      }),
    ];
    renderWithHub(<DashboardPage initialPage="new-conversation" />);

    const prompt = await screen.findByLabelText("Conversation prompt");
    fireEvent.change(prompt, { target: { value: "Build the canvas" } });
    fireEvent.click(screen.getByRole("button", { name: "Send prompt" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("conversation_create", {
        projectId: "p1",
        kind: "group_chat",
        title: null,
        taskId: null,
      }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("chat_send", {
        conversationId: "c1",
        body: "Build the canvas",
        targetAgentId: null,
        providerId: null,
        modelId: null,
      }),
    );
    expect(await screen.findByText("Reply text")).toBeInTheDocument();
    expect(screen.queryByLabelText("Conversation prompt")).not.toBeInTheDocument();
  });

  it("Group Chat sends a message and shows the human-visible transcript", async () => {
    handlers.chat_send = () => ({
      sent: message({ id: "msg-2", body: "Hello room" }),
      reply: message({
        id: "msg-3",
        sender_kind: "agent",
        sender_name: "leader-1",
        sender_tier: "leader",
        body: "Agent reply",
      }),
    });
    handlers.conversation_messages = () => [
      message({ id: "msg-1", body: "Existing hello" }),
      message({
        id: "msg-4",
        sender_kind: "agent",
        sender_name: "leader-1",
        sender_tier: "leader",
        body: "Agent reply",
      }),
    ];
    renderWithHub(<DashboardPage initialPage="chat" />);

    expect(await screen.findByText("Existing hello")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Message"), { target: { value: "Hello room" } });
    fireEvent.click(screen.getByRole("button", { name: "Send message" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("chat_send", {
        conversationId: "c1",
        body: "Hello room",
        targetAgentId: null,
        providerId: null,
        modelId: null,
      }),
    );
    expect(await screen.findByText("Agent reply")).toBeInTheDocument();
  });

  it("renders a single chat widget per agent even across multiple replies", async () => {
    handlers.conversation_messages = () => [
      message({ id: "msg-h1", body: "First question" }),
      message({
        id: "msg-a1",
        sender_kind: "agent",
        sender_id: "ag-leader",
        sender_name: "Opus",
        sender_tier: "leader",
        model_used: "subq:subq-savant-1.4",
        body: "First leader answer",
      }),
      message({ id: "msg-h2", body: "Follow-up question" }),
      message({
        id: "msg-a2",
        sender_kind: "agent",
        sender_id: "ag-leader",
        sender_name: "Opus",
        sender_tier: "leader",
        model_used: "subq:subq-savant-1.4",
        body: "Second leader answer",
      }),
      message({
        id: "msg-a3",
        sender_kind: "agent",
        sender_id: "ag-rev",
        sender_name: "Sonnet",
        sender_tier: "reviewer",
        body: "Reviewer check passed",
      }),
    ];

    const { container } = renderWithHub(<DashboardPage initialPage="chat" />);

    expect(await screen.findByText("First question")).toBeInTheDocument();
    expect(screen.getByText("Follow-up question")).toBeInTheDocument();

    // Two distinct agents (Opus and Sonnet) -> exactly 2 agent widgets, never duplicated per reply.
    const agentWidgets = container.querySelectorAll(".h-agent-message");
    expect(agentWidgets).toHaveLength(2);

    // Expanding Opus's single chat drawer displays both chronological replies inside it.
    fireEvent.click(screen.getByText("Opus").closest("button") as HTMLButtonElement);
    expect(screen.getByText("First leader answer")).toBeInTheDocument();
    expect(screen.getByText("Second leader answer")).toBeInTheDocument();
  });
});

describe("MemoryPage", () => {
  it("lists memory, upvotes, promotes, adds and searches entries", async () => {
    renderWithHub(<MemoryPage />);

    expect(await screen.findByText("Lockfile trap")).toBeInTheDocument();
    expect(screen.getByText("Global rule")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Upvote (2)" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("memory_upvote", { memoryId: "m1" }),
    );

    fireEvent.click(screen.getAllByRole("button", { name: "Promote" })[0]);
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("memory_promote", { memoryId: "m1" }),
    );

    fireEvent.click(screen.getByRole("button", { name: "+ Add memory" }));
    fireEvent.change(await screen.findByLabelText("Memory title"), {
      target: { value: "New lesson" },
    });
    fireEvent.change(screen.getByLabelText("Memory body"), {
      target: { value: "Body text" },
    });
    fireEvent.change(screen.getByLabelText("Tags"), { target: { value: "tag1, tag2" } });
    fireEvent.click(screen.getByRole("button", { name: "Save memory" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("memory_create", {
        input: {
          workspace_id: "ws-1",
          project_id: "p1",
          task_id: null,
          scope: "project",
          kind: "lesson",
          title: "New lesson",
          body: "Body text",
          tags: ["tag1", "tag2"],
        },
      }),
    );
    expect(await screen.findByText("Memory saved.")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Search memory"), { target: { value: "canvas" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("memory_search", {
        query: "canvas",
        workspaceId: "ws-1",
        projectId: "p1",
        scope: null,
        kind: null,
        limit: null,
      }),
    );
  });
});

describe("SideQuestionPane", () => {
  it("streams a reply with the selected model, promotes it and clears the thread", async () => {
    handlers.conversation_create = () => ({
      ...CONVERSATION,
      id: "sq1",
      kind: "side_question",
      title: "Side Question",
      task_id: "t1",
    });
    const reply = deferred<unknown>();
    handlers.chat_send = () => reply.promise;
    renderWithHub(<SideQuestionPane selectedTaskId="t1" />);

    expect(await screen.findByLabelText("Message")).toBeInTheDocument();
    expect(await screen.findByText("OpenAI · GPT-4o mini")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Message"), { target: { value: "What is this?" } });
    fireEvent.click(screen.getByRole("button", { name: "Send message" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("conversation_create", {
        projectId: "p1",
        kind: "side_question",
        title: "Side Question",
        taskId: "t1",
      }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("chat_send", {
        conversationId: "sq1",
        body: "What is this?",
        targetAgentId: null,
        providerId: "openai",
        modelId: "gpt-4o-mini",
      }),
    );

    emitHubEvent({
      seq: 1,
      ts: 1,
      kind: "chat.stream_delta",
      workspace_id: "ws-1",
      project_id: "p1",
      entity: { type: "conversation", id: "sq1" },
      data: { conversation_id: "sq1", agent_id: "a1", delta: "Partial " },
    });
    expect(await screen.findByText("Partial")).toBeInTheDocument();

    reply.resolve({
      sent: message({ id: "sq-human", conversation_id: "sq1", body: "What is this?" }),
      reply: message({
        id: "sq-reply",
        conversation_id: "sq1",
        sender_kind: "agent",
        sender_name: "leader-1",
        sender_tier: "leader",
        body: "Side answer body",
        model_used: "gpt-4o-mini",
      }),
    });
    expect(await screen.findByText("Side answer body")).toBeInTheDocument();

    const promoteButton = screen.getByRole("button", { name: "Promote" });
    await waitFor(() => expect(promoteButton).not.toBeDisabled());
    fireEvent.click(promoteButton);
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("chat_side_question_promote", {
        conversationId: "sq1",
        messageId: "sq-reply",
      }),
    );
    expect(await screen.findByText("Answer promoted to Chat.")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Clear side question" }));
    expect(await screen.findByText("No side questions yet")).toBeInTheDocument();
  });
});

describe("TerminalPane", () => {
  it("runs a command in the project shell, streams output, stops a run and keeps history", async () => {
    const run = deferred<unknown>();
    handlers.terminal_run = () => run.promise;
    handlers.terminal_kill = () => true;
    renderWithHub(<TerminalPane />);

    const input = await screen.findByLabelText("Terminal command");
    await screen.findByText(/C:\/repo/);
    fireEvent.change(input, { target: { value: "echo hi" } });
    fireEvent.click(screen.getByRole("button", { name: "Run command" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("terminal_run", {
        projectId: "p1",
        shell: "pwsh",
        command: "echo hi",
      }),
    );

    emitHubEvent({
      seq: 2,
      ts: 2,
      kind: "terminal.output",
      workspace_id: "ws-1",
      project_id: "p1",
      entity: { type: "terminal", id: "run-1" },
      data: {
        run_id: "run-1",
        stream: "meta",
        text: "",
        done: false,
        exit_code: null,
        duration_ms: null,
        killed: false,
        timed_out: false,
      },
    });
    emitHubEvent({
      seq: 3,
      ts: 3,
      kind: "terminal.output",
      workspace_id: "ws-1",
      project_id: "p1",
      entity: { type: "terminal", id: "run-1" },
      data: {
        run_id: "run-1",
        stream: "stdout",
        text: "hi\n",
        done: false,
        exit_code: null,
        duration_ms: null,
        killed: false,
        timed_out: false,
      },
    });
    expect(await screen.findByText("hi")).toBeInTheDocument();
    expect(screen.getByText("pwsh > echo hi")).toBeInTheDocument();

    const stop = screen.getByRole("button", { name: "Stop terminal" });
    await waitFor(() => expect(stop).not.toBeDisabled());
    fireEvent.click(stop);
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("terminal_kill", { runId: "run-1" }),
    );

    emitHubEvent({
      seq: 4,
      ts: 4,
      kind: "terminal.output",
      workspace_id: "ws-1",
      project_id: "p1",
      entity: { type: "terminal", id: "run-1" },
      data: {
        run_id: "run-1",
        stream: "meta",
        text: "",
        done: true,
        exit_code: 0,
        duration_ms: 5,
        killed: false,
        timed_out: false,
      },
    });
    run.resolve({ run_id: "run-1", exit_code: 0, duration_ms: 5, killed: false, timed_out: false });
    expect(await screen.findByText("Last run: exit 0 · 5ms")).toBeInTheDocument();

    const nextInput = screen.getByLabelText("Terminal command");
    fireEvent.keyDown(nextInput, { key: "ArrowUp" });
    await waitFor(() => expect(nextInput).toHaveValue("echo hi"));

    fireEvent.click(screen.getByRole("button", { name: "Clear terminal" }));
    await waitFor(() => expect(screen.queryByText("pwsh > echo hi")).not.toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "New shell tab" }));
    expect(await screen.findByText("bun")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Close shell tab" }));
    await waitFor(() => expect(screen.queryByText("bun")).not.toBeInTheDocument());
  });
});
