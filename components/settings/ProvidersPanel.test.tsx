import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import ModelPanel from "@/components/settings/ModelPanel";
import ProvidersPanel from "@/components/settings/ProvidersPanel";
import type { ProviderSummaryDto } from "@/lib/hub/bindings/ProviderSummaryDto";
import { HubProvider } from "@/lib/hub/react";

const workspace = {
  id: "ws-1",
  name: "WS",
  description: null,
  root_path: null,
  status: "active",
  created_at: 1,
  updated_at: 1,
  last_opened_at: null,
};

const project = {
  id: "p-1",
  workspace_id: "ws-1",
  name: "Proj",
  slug: "proj",
  repo_path: "/repo",
  base_branch: "main",
  integration_branch: null,
  integration_worktree_path: null,
  status: "active",
  paused_reason: null,
  created_at: 1,
  updated_at: 1,
};

function provider(
  partial: Partial<ProviderSummaryDto> & { id: string; display_name: string },
): ProviderSummaryDto {
  return {
    kind: "builtin",
    protocol: "openai-chat",
    base_url: "https://api.example.com/v1",
    auth_kinds: ["api_key"],
    connected: false,
    status: "disconnected",
    credential_kind: null,
    key_preview: null,
    account_label: null,
    enabled: true,
    local_only_safe: false,
    model_count: 0,
    preset_id: null,
    presets: [],
    last_health_at: null,
    last_health_ok: null,
    last_health_msg: null,
    models: [],
    ...partial,
  };
}

const claudeModels = [
  {
    provider_id: "anthropic",
    model_id: "claude-opus-4",
    label: "Claude Opus 4",
    protocol_override: null,
    api_base_url_override: null,
    context_window: 200000,
    max_output_tokens: 32000,
    supports_vision: true,
    supports_reasoning: true,
    reasoning_efforts: ["low", "medium", "high"],
    supports_prompt_cache: true,
    source: "builtin",
  },
  {
    provider_id: "anthropic",
    model_id: "claude-sonnet-4",
    label: "Claude Sonnet 4",
    protocol_override: null,
    api_base_url_override: null,
    context_window: 200000,
    max_output_tokens: 32000,
    supports_vision: true,
    supports_reasoning: true,
    reasoning_efforts: ["low", "medium", "high"],
    supports_prompt_cache: true,
    source: "builtin",
  },
];

const anthropic = provider({
  id: "anthropic",
  display_name: "Anthropic",
  protocol: "anthropic-messages",
  base_url: "https://api.anthropic.com/v1",
  auth_kinds: ["oauth_pkce", "cli_import", "api_key"],
  model_count: 2,
  models: claudeModels,
});
const openai = provider({
  id: "openai",
  display_name: "OpenAI",
  protocol: "openai-responses",
  base_url: "https://api.openai.com/v1",
  auth_kinds: ["oauth_pkce", "device_code", "cli_import", "api_key"],
  connected: true,
  status: "key_set",
  credential_kind: "api_key",
  key_preview: "sk-••••4f2a",
});
const google = provider({
  id: "google",
  display_name: "Google Gemini",
  protocol: "gemini-interactions",
  base_url: "https://generativelanguage.googleapis.com/v1beta",
  auth_kinds: ["api_key", "oauth_pkce"],
});
const customEndpoint = provider({
  id: "custom_1",
  display_name: "LiteLLM",
  kind: "custom",
  base_url: "https://gateway.example.com/v1",
  auth_kinds: ["api_key"],
  connected: true,
  status: "key_set",
  credential_kind: "api_key",
  key_preview: "sk-••••9999",
  model_count: 1,
});
const ollama = provider({
  id: "ollama",
  display_name: "Ollama",
  kind: "local",
  base_url: "http://127.0.0.1:11434/v1",
  auth_kinds: ["local"],
  connected: true,
  status: "local",
  local_only_safe: true,
});

const providers = [anthropic, openai, google, customEndpoint, ollama];

let extraHandler: ((command: string, args: Record<string, unknown>) => unknown) | null = null;

beforeEach(() => {
  extraHandler = null;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown> = {}) => {
    if (extraHandler) {
      const handled = extraHandler(command, args);
      if (handled !== undefined) return handled;
    }
    switch (command) {
      case "settings_get":
        return null;
      case "workspace_list":
        return [workspace];
      case "project_list":
        return [project];
      case "provider_list":
        return providers;
      case "provider_cli_detect":
        return [
          {
            provider_id: "openai",
            kind: "codex",
            path: "C:/Users/test/.codex/auth.json",
            available: true,
          },
        ];
      case "provider_oauth_start":
        return {
          session_id: "s1",
          authorize_url: "https://auth.example.test/authorize?state=abc",
          user_code: null,
          verification_uri: null,
          flow_kind: "pkce_loopback",
        };
      case "provider_oauth_complete":
        return {
          ...anthropic,
          connected: true,
          status: "signed_in",
          credential_kind: "oauth",
          account_label: "user@example.test",
          key_preview: "sk-••••abcd",
        };
      case "provider_oauth_cancel":
        return null;
      case "provider_set_api_key":
        return {
          ...openai,
          connected: true,
          status: "key_set",
          credential_kind: "api_key",
          key_preview: "sk-••••1234",
        };
      case "provider_disconnect":
        return { ...openai, connected: false, status: "disconnected", credential_kind: null };
      case "provider_test_connection":
        return { ok: true, latency_ms: 42, message: "Connected (HTTP 200)" };
      case "provider_refresh_models":
        return { added: 2, updated: 0, total: 2 };
      case "provider_custom_upsert":
        return {
          ...customEndpoint,
          id: "custom_new",
          display_name: (args.input as { display_name: string }).display_name,
        };
      case "provider_custom_delete":
        return null;
      case "tier_route_list":
        return [];
      case "tier_route_set": {
        const chain = args.chain as Record<string, unknown>[];
        return chain.map((entry, index) => ({
          id: `tr-${index}`,
          scope: args.scope,
          scope_ref: args.scope_ref,
          role: args.role,
          priority: index,
          ...entry,
          updated_at: 10,
        }));
      }
      default:
        return null;
    }
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async () => () => {});
});

function renderWithHub(node: React.ReactNode) {
  return render(<HubProvider available>{node}</HubProvider>);
}

describe("ProvidersPanel", () => {
  it("starts an OAuth flow and completes it with a manual callback URL", async () => {
    renderWithHub(<ProvidersPanel activeTab={0} />);

    const anthropicTitle = await screen.findByText("Anthropic");
    const row = anthropicTitle.closest("li");
    expect(row).not.toBeNull();
    fireEvent.click(within(row as HTMLElement).getByRole("button", { name: "Connect" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("provider_oauth_start", {
        workspaceId: "ws-1",
        providerId: "anthropic",
      }),
    );
    expect(await screen.findByText("Sign-in URL")).toBeInTheDocument();
    expect(screen.getByText(/auth\.example\.test\/authorize/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Callback URL or authorization code (optional)"), {
      target: { value: "http://127.0.0.1:5555/callback?code=abc&state=xyz" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Complete sign-in" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("provider_oauth_complete", {
        sessionId: "s1",
        manualCode: "http://127.0.0.1:5555/callback?code=abc&state=xyz",
      }),
    );
    expect(await screen.findByText("Anthropic connected.")).toBeInTheDocument();
  });

  it("saves an API key and tests the connection", async () => {
    renderWithHub(<ProvidersPanel activeTab={1} />);

    const openaiTitle = await screen.findByText("OpenAI");
    const row = openaiTitle.closest("li") as HTMLElement;
    fireEvent.change(within(row).getByLabelText("API key"), {
      target: { value: "sk-test-key-1234" },
    });
    fireEvent.click(within(row).getByRole("button", { name: "Save key" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("provider_set_api_key", {
        workspaceId: "ws-1",
        providerId: "openai",
        apiKey: "sk-test-key-1234",
        label: null,
      }),
    );
    expect(await within(row).findByText("Key saved for OpenAI.")).toBeInTheDocument();

    fireEvent.click(within(row).getByRole("button", { name: "Test" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("provider_test_connection", {
        workspaceId: "ws-1",
        providerId: "openai",
      }),
    );
    expect(await within(row).findByText("Connection OK")).toBeInTheDocument();
    expect(within(row).getByText(/42 ms/)).toBeInTheDocument();
  });

  it("creates a custom endpoint with a manual model", async () => {
    renderWithHub(<ProvidersPanel activeTab={2} />);

    fireEvent.change(await screen.findByLabelText("Display name"), {
      target: { value: "My Gateway" },
    });
    fireEvent.change(screen.getByLabelText("Base URL"), {
      target: { value: "https://gateway.example.com/v1" },
    });
    fireEvent.change(screen.getByLabelText("Manual model id (optional)"), {
      target: { value: "glm-4.6" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add endpoint" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("provider_custom_upsert", {
        workspaceId: "ws-1",
        input: expect.objectContaining({
          id: null,
          display_name: "My Gateway",
          protocol: "openai-chat",
          base_url: "https://gateway.example.com/v1",
          requires_key: true,
          api_key: null,
          headers: {},
          models: [
            expect.objectContaining({
              model_id: "glm-4.6",
              supports_prompt_cache: true,
            }),
          ],
        }),
      }),
    );
    expect(await screen.findByText("My Gateway saved.")).toBeInTheDocument();
  });

  it("rejects malformed custom headers before calling the Hub", async () => {
    renderWithHub(<ProvidersPanel activeTab={2} />);

    fireEvent.change(await screen.findByLabelText("Display name"), {
      target: { value: "Bad headers" },
    });
    fireEvent.change(screen.getByLabelText("Base URL"), {
      target: { value: "https://gateway.example.com/v1" },
    });
    fireEvent.change(screen.getByLabelText("Non-secret headers (JSON, optional)"), {
      target: { value: "{not json" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add endpoint" }));

    expect(await screen.findByText("Custom headers must be valid JSON.")).toBeInTheDocument();
    expect(
      invokeMock.mock.calls.some(([command]) => command === "provider_custom_upsert"),
    ).toBe(false);
  });
});

describe("ModelPanel", () => {
  it("saves the main leader route and switches to a project override scope", async () => {
    renderWithHub(<ModelPanel activeTab={0} />);

    await screen.findByRole("button", { name: "Save leader route" });
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Save leader route" })).not.toBeDisabled(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Save leader route" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("tier_route_set", {
        scope: "workspace",
        scopeRef: "ws-1",
        role: "leader",
        chain: [
          {
            provider_id: "anthropic",
            model_id: "claude-opus-4",
            reasoning_effort: null,
            context_override: null,
            allow_cross_provider: true,
          },
        ],
      }),
    );
    expect(await screen.findByText(/Leader route saved/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Project override" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("tier_route_list", {
        scope: "project",
        scopeRef: "p-1",
      }),
    );
  });

  it("adds a fallback entry to a tier chain", async () => {
    renderWithHub(<ModelPanel activeTab={2} />);

    await screen.findByRole("button", { name: "Save leader route" });
    await waitFor(() =>
      expect(screen.getAllByRole("button", { name: "Add fallback" })[0]).not.toBeDisabled(),
    );
    fireEvent.click(screen.getAllByRole("button", { name: "Add fallback" })[0]);
    expect(screen.getByText("Fallback 1")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Save leader route" }));
    await waitFor(() => {
      const call = invokeMock.mock.calls.find(([command]) => command === "tier_route_set");
      expect(call).toBeTruthy();
      const chain = (call?.[1] as { chain: unknown[] }).chain;
      expect(chain).toHaveLength(2);
    });
  });
});
