"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import StatusBadge from "@/components/ui/StatusBadge";
import Switch from "@/components/ui/Switch";
import Tag from "@/components/ui/Tag";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import type { CustomProviderInputDto } from "@/lib/hub/bindings/CustomProviderInputDto";
import type { OAuthStartDto } from "@/lib/hub/bindings/OAuthStartDto";
import type { ProviderSummaryDto } from "@/lib/hub/bindings/ProviderSummaryDto";
import type { TestConnectionDto } from "@/lib/hub/bindings/TestConnectionDto";
import { hub } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

const PROTOCOLS = [
  "openai-chat",
  "openai-responses",
  "anthropic-messages",
  "gemini-interactions",
];

const SIGN_IN_KINDS = ["oauth_pkce", "device_code", "openrouter_pkce", "cli_import"];

function providerDescription(provider: ProviderSummaryDto): string {
  if (!provider.connected) return "No account connected yet.";
  if (provider.credential_kind === "api_key") {
    return `API key · ${provider.key_preview ?? "stored in keychain"}`;
  }
  const parts: string[] = [];
  if (provider.credential_kind === "cli_import") parts.push("Imported CLI session");
  else if (provider.credential_kind === "oauth") parts.push("OAuth account");
  else parts.push("Connected");
  if (provider.account_label) parts.push(provider.account_label);
  if (provider.key_preview) parts.push(provider.key_preview);
  return parts.join(" · ");
}

function healthSummary(provider: ProviderSummaryDto): string | null {
  if (provider.last_health_ok === null || provider.last_health_ok === undefined) return null;
  const status = provider.last_health_ok ? "Healthy" : "Unhealthy";
  return provider.last_health_msg ? `${status}: ${provider.last_health_msg}` : `${status}.`;
}

function AccountsTab({
  workspaceId,
  providers,
}: {
  workspaceId: string;
  providers: ProviderSummaryDto[];
}) {
  const { available } = useHub();
  const cliHints = useHubQuery("providerCliHints", () => hub.providerCliDetect(), {
    enabled: available,
  });
  const startOauth = useHubMutation((providerId: string) =>
    hub.providerOauthStart(workspaceId, providerId),
  );
  const completeOauth = useHubMutation((sessionId: string, manualCode?: string) =>
    hub.providerOauthComplete(sessionId, manualCode),
  );
  const cancelOauth = useHubMutation((sessionId: string) => hub.providerOauthCancel(sessionId));
  const cliImport = useHubMutation((providerId: string) =>
    hub.providerCliImport(workspaceId, providerId),
  );
  const disconnect = useHubMutation((providerId: string) =>
    hub.providerDisconnect(workspaceId, providerId),
  );

  const [flow, setFlow] = useState<{ provider: ProviderSummaryDto; session: OAuthStartDto } | null>(
    null,
  );
  const [manualCode, setManualCode] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const accounts = providers.filter(
    (provider) =>
      provider.kind === "builtin" &&
      provider.auth_kinds.some((kind) => SIGN_IN_KINDS.includes(kind)),
  );
  const hints = cliHints.data ?? [];

  const finish = async () => {
    if (!flow) return;
    setNotice(null);
    const code =
      flow.session.flow_kind === "device_code" ? undefined : manualCode.trim() || undefined;
    const result = await completeOauth.run(flow.session.session_id, code);
    if (result) {
      setNotice(`${flow.provider.display_name} connected.`);
      setFlow(null);
      setManualCode("");
    }
  };

  return (
    <div className="settings-stack settings-stack--lg">
      <Alert
        tone="info"
        title="Keys stay in your keychain"
        text="API keys and OAuth tokens are stored in the OS keychain. Hierarchy never shows a full secret again."
      />
      {notice ? <Alert tone="success" title="Account updated" text={notice} /> : null}
      {startOauth.error ? <HubErrorAlert error={startOauth.error} /> : null}
      {completeOauth.error ? <HubErrorAlert error={completeOauth.error} /> : null}
      {cancelOauth.error ? <HubErrorAlert error={cancelOauth.error} /> : null}
      {cliImport.error ? <HubErrorAlert error={cliImport.error} /> : null}
      {disconnect.error ? <HubErrorAlert error={disconnect.error} /> : null}
      {cliHints.error ? <HubErrorAlert error={cliHints.error} onRetry={cliHints.refresh} /> : null}

      {flow ? (
        <section aria-label="Complete sign-in" className="settings-section">
          <h3 className="settings-section-label">SIGN IN TO {flow.provider.display_name.toUpperCase()}</h3>
          <Alert
            tone="info"
            title="Finish sign-in in your browser"
            text={
              flow.session.flow_kind === "device_code"
                ? "Open the verification page, enter the code below, then complete sign-in."
                : "Open the sign-in page. If the browser cannot reach the loopback listener, paste the callback URL or code below."
            }
          />
          {flow.session.user_code ? (
            <div className="s-row s-row--card">
              <div className="s-row__copy">
                <span className="s-row__title">{flow.session.user_code}</span>
                <span className="s-row__desc">{flow.session.verification_uri ?? flow.session.authorize_url}</span>
              </div>
              <Tag tone="sun">Device code</Tag>
            </div>
          ) : null}
          <div className="s-row s-row--card">
            <div className="s-row__copy">
              <span className="s-row__title">Sign-in URL</span>
              <span className="s-row__desc">{flow.session.authorize_url}</span>
            </div>
            <div className="settings-actions">
              <Button
                tone="secondary"
                size="sm"
                disabled={completeOauth.pending}
                onClick={() => {
                  if (typeof window !== "undefined") {
                    window.open(flow.session.authorize_url, "_blank", "noopener,noreferrer");
                  }
                }}
              >
                Open page
              </Button>
              <Button
                tone="ghost"
                size="sm"
                onClick={() => {
                  void navigator.clipboard?.writeText(flow.session.authorize_url).then(() => setCopied(true));
                }}
              >
                {copied ? "Copied URL" : "Copy URL"}
              </Button>
            </div>
          </div>
          {flow.session.flow_kind !== "device_code" ? (
            <Input
              label="Callback URL or authorization code (optional)"
              hint="Leave empty if the loopback callback reached Hierarchy."
              placeholder="http://127.0.0.1:.../callback?code=..."
              value={manualCode}
              onChange={(event) => setManualCode(event.target.value)}
            />
          ) : null}
          <div className="settings-actions">
            <Button tone="primary" size="sm" disabled={completeOauth.pending} onClick={() => void finish()}>
              {completeOauth.pending ? "Waiting for sign-in…" : "Complete sign-in"}
            </Button>
            <Button
              tone="secondary"
              size="sm"
              disabled={cancelOauth.pending}
              onClick={async () => {
                const sessionId = flow.session.session_id;
                await cancelOauth.run(sessionId);
                setFlow(null);
                setManualCode("");
              }}
            >
              Cancel
            </Button>
          </div>
        </section>
      ) : null}

      <section aria-label="Connected accounts" className="settings-section">
        <h3 className="settings-section-label">ACCOUNTS</h3>
        {accounts.length === 0 ? (
          <EmptyState icon="key" title="No sign-in providers" text="Built-in providers appear here." />
        ) : (
          <ul className="settings-list">
            {accounts.map((provider) => {
              const hint = hints.find(
                (item) => item.provider_id === provider.id && item.available,
              );
              const supportsOauth = provider.auth_kinds.some((kind) =>
                ["oauth_pkce", "device_code", "openrouter_pkce"].includes(kind),
              );
              const busy =
                startOauth.pending || disconnect.pending || cliImport.pending || completeOauth.pending;
              return (
                <li key={provider.id} className="s-row s-row--card">
                  <div className="s-row__copy">
                    <span className="s-row__title">{provider.display_name}</span>
                    <span className="s-row__desc">{providerDescription(provider)}</span>
                  </div>
                  <div className="s-row__right">
                    <StatusBadge status={provider.connected ? "approved" : "pending"}>
                      {provider.connected ? "Connected" : "Not connected"}
                    </StatusBadge>
                    {supportsOauth ? (
                      <Button
                        tone={provider.connected ? "secondary" : "primary"}
                        size="sm"
                        disabled={busy}
                        onClick={async () => {
                          setNotice(null);
                          const session = await startOauth.run(provider.id);
                          if (session) {
                            setFlow({ provider, session });
                            setManualCode("");
                            setCopied(false);
                          }
                        }}
                      >
                        {provider.connected ? "Sign in again" : "Connect"}
                      </Button>
                    ) : null}
                    {hint ? (
                      <Button
                        tone="secondary"
                        size="sm"
                        disabled={busy}
                        onClick={async () => {
                          setNotice(null);
                          const result = await cliImport.run(provider.id);
                          if (result) setNotice(`Imported ${hint.kind} CLI session for ${provider.display_name}.`);
                        }}
                      >
                        Import {hint.kind} CLI
                      </Button>
                    ) : null}
                    {provider.connected ? (
                      <Button
                        tone="ghost"
                        size="sm"
                        disabled={busy}
                        onClick={async () => {
                          setNotice(null);
                          const result = await disconnect.run(provider.id);
                          if (result) setNotice(`${provider.display_name} disconnected.`);
                        }}
                      >
                        Disconnect
                      </Button>
                    ) : null}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}

function ApiKeyRow({
  workspaceId,
  provider,
}: {
  workspaceId: string;
  provider: ProviderSummaryDto;
}) {
  const saveKey = useHubMutation((apiKey: string, label?: string) =>
    hub.providerSetApiKey(workspaceId, provider.id, apiKey, label),
  );
  const disconnect = useHubMutation(() => hub.providerDisconnect(workspaceId, provider.id));
  const test = useHubMutation(() => hub.providerTestConnection(workspaceId, provider.id));
  const refresh = useHubMutation(() => hub.providerRefreshModels(workspaceId, provider.id));

  const [apiKey, setApiKey] = useState("");
  const [label, setLabel] = useState("");
  const [saved, setSaved] = useState<string | null>(null);
  const [probe, setProbe] = useState<TestConnectionDto | null>(null);
  const [modelsMsg, setModelsMsg] = useState<string | null>(null);

  const busy = saveKey.pending || disconnect.pending || test.pending || refresh.pending;

  return (
    <li className="s-row s-row--card settings-provider-row">
      <div className="s-row__copy">
        <span className="s-row__title">
          {provider.display_name} <Tag tone="neutral">{provider.protocol}</Tag>
        </span>
        <span className="s-row__desc">{providerDescription(provider)}</span>
        <span className="s-row__desc">{provider.base_url}</span>
        {healthSummary(provider) ? (
          <span className="s-row__desc">{healthSummary(provider)}</span>
        ) : null}
        {saved ? <span className="s-row__desc">{saved}</span> : null}
        {modelsMsg ? <span className="s-row__desc">{modelsMsg}</span> : null}
        {probe ? (
          <Alert
            tone={probe.ok ? "success" : "danger"}
            title={probe.ok ? "Connection OK" : "Connection failed"}
            text={`${probe.message} · ${probe.latency_ms} ms`}
          />
        ) : null}
        {saveKey.error ? <HubErrorAlert error={saveKey.error} /> : null}
        {disconnect.error ? <HubErrorAlert error={disconnect.error} /> : null}
        {test.error ? <HubErrorAlert error={test.error} /> : null}
        {refresh.error ? <HubErrorAlert error={refresh.error} /> : null}
      </div>
      <div className="settings-provider-controls">
        <StatusBadge status={provider.connected ? "approved" : "pending"}>
          {provider.connected ? "Key set" : "No key"}
        </StatusBadge>
        <Input
          label="API key"
          type="password"
          autoComplete="off"
          placeholder={provider.connected ? "Paste a new key to replace" : "Paste API key"}
          value={apiKey}
          onChange={(event) => setApiKey(event.target.value)}
        />
        <Input
          label="Label (optional)"
          placeholder="e.g. Personal account"
          value={label}
          onChange={(event) => setLabel(event.target.value)}
        />
        <div className="settings-actions">
          <Button
            tone="primary"
            size="sm"
            disabled={busy || apiKey.trim() === ""}
            onClick={async () => {
              setSaved(null);
              setProbe(null);
              const result = await saveKey.run(apiKey.trim(), label.trim() || undefined);
              if (result) {
                setSaved(`Key saved for ${provider.display_name}.`);
                setApiKey("");
                setLabel("");
              }
            }}
          >
            {saveKey.pending ? "Saving…" : "Save key"}
          </Button>
          <Button
            tone="secondary"
            size="sm"
            disabled={busy}
            onClick={async () => {
              setProbe(null);
              const result = await test.run();
              if (result) setProbe(result);
            }}
          >
            {test.pending ? "Testing…" : "Test"}
          </Button>
          <Button
            tone="secondary"
            size="sm"
            disabled={busy || !provider.connected}
            onClick={async () => {
              setModelsMsg(null);
              const result = await refresh.run();
              if (result) {
                setModelsMsg(`Models refreshed: ${result.total} total (${result.added} new, ${result.updated} updated).`);
              }
            }}
          >
            {refresh.pending ? "Refreshing…" : "Refresh models"}
          </Button>
          <Button
            tone="ghost"
            size="sm"
            disabled={busy || !provider.connected}
            onClick={async () => {
              setSaved(null);
              setProbe(null);
              const result = await disconnect.run();
              if (result) setSaved(`${provider.display_name} disconnected.`);
            }}
          >
            Disconnect
          </Button>
        </div>
      </div>
    </li>
  );
}

function ApiKeysTab({
  workspaceId,
  providers,
}: {
  workspaceId: string;
  providers: ProviderSummaryDto[];
}) {
  const keyProviders = providers.filter(
    (provider) => provider.kind !== "custom" && provider.auth_kinds.includes("api_key"),
  );
  return (
    <div className="settings-stack settings-stack--lg">
      <Alert
        tone="info"
        title="Bring your own key"
        text="Keys are validated, written to the OS keychain in chunks, and shown only as a masked preview."
      />
      {keyProviders.length === 0 ? (
        <EmptyState icon="key" title="No API key providers" text="Add a custom endpoint to use your own key." />
      ) : (
        <ul className="settings-list">
          {keyProviders.map((provider) => (
            <ApiKeyRow key={provider.id} workspaceId={workspaceId} provider={provider} />
          ))}
        </ul>
      )}
    </div>
  );
}

function CustomEndpointsTab({
  workspaceId,
  providers,
}: {
  workspaceId: string;
  providers: ProviderSummaryDto[];
}) {
  const upsert = useHubMutation((input: CustomProviderInputDto) =>
    hub.providerCustomUpsert(workspaceId, input),
  );
  const remove = useHubMutation((providerId: string) =>
    hub.providerCustomDelete(workspaceId, providerId),
  );
  const test = useHubMutation((providerId: string) =>
    hub.providerTestConnection(workspaceId, providerId),
  );
  const refresh = useHubMutation((providerId: string) =>
    hub.providerRefreshModels(workspaceId, providerId),
  );

  const [editingId, setEditingId] = useState<string | null>(null);
  const [displayName, setDisplayName] = useState("");
  const [protocol, setProtocol] = useState(PROTOCOLS[0]);
  const [baseUrl, setBaseUrl] = useState("");
  const [requiresKey, setRequiresKey] = useState(true);
  const [apiKey, setApiKey] = useState("");
  const [headersText, setHeadersText] = useState("");
  const [modelId, setModelId] = useState("");
  const [modelLabel, setModelLabel] = useState("");
  const [contextWindow, setContextWindow] = useState("");
  const [maxOutput, setMaxOutput] = useState("");
  const [vision, setVision] = useState(false);
  const [reasoning, setReasoning] = useState(false);
  const [inputPrice, setInputPrice] = useState("");
  const [outputPrice, setOutputPrice] = useState("");
  const [cachedPrice, setCachedPrice] = useState("");
  const [localError, setLocalError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [probe, setProbe] = useState<{ providerId: string; result: TestConnectionDto } | null>(null);

  const custom = providers.filter((provider) => provider.kind === "custom");

  const resetForm = () => {
    setEditingId(null);
    setDisplayName("");
    setProtocol(PROTOCOLS[0]);
    setBaseUrl("");
    setRequiresKey(true);
    setApiKey("");
    setHeadersText("");
    setModelId("");
    setModelLabel("");
    setContextWindow("");
    setMaxOutput("");
    setVision(false);
    setReasoning(false);
    setInputPrice("");
    setOutputPrice("");
    setCachedPrice("");
    setLocalError(null);
  };

  const loadForEdit = (provider: ProviderSummaryDto) => {
    const model = provider.models[0];
    setEditingId(provider.id);
    setDisplayName(provider.display_name);
    setProtocol(provider.protocol);
    setBaseUrl(provider.base_url);
    setRequiresKey(provider.auth_kinds.includes("api_key"));
    setApiKey("");
    setHeadersText("");
    setModelId(model?.model_id ?? "");
    setModelLabel(model?.label ?? "");
    setContextWindow(model ? String(model.context_window) : "");
    setMaxOutput(model ? String(model.max_output_tokens) : "");
    setVision(Boolean(model?.supports_vision));
    setReasoning(Boolean(model?.supports_reasoning));
    setInputPrice("");
    setOutputPrice("");
    setCachedPrice("");
    setLocalError(null);
    setNotice(null);
  };

  const submit = async () => {
    setLocalError(null);
    setNotice(null);
    if (!displayName.trim()) {
      setLocalError("Display name is required.");
      return;
    }
    if (!baseUrl.trim()) {
      setLocalError("Base URL is required.");
      return;
    }
    let headers: Record<string, string> = {};
    if (headersText.trim()) {
      try {
        const parsed = JSON.parse(headersText);
        if (
          typeof parsed !== "object" ||
          parsed === null ||
          Array.isArray(parsed) ||
          Object.values(parsed).some((value) => typeof value !== "string")
        ) {
          setLocalError("Custom headers must be a JSON object with string values.");
          return;
        }
        headers = parsed as Record<string, string>;
      } catch {
        setLocalError("Custom headers must be valid JSON.");
        return;
      }
    }
    const inPrice = inputPrice.trim() ? Number(inputPrice) : null;
    const outPrice = outputPrice.trim() ? Number(outputPrice) : null;
    const caPrice = cachedPrice.trim() ? Number(cachedPrice) : null;
    if ((inPrice === null) !== (outPrice === null)) {
      setLocalError("Provide both input and output prices, or neither.");
      return;
    }
    if (
      (inPrice !== null && (!Number.isFinite(inPrice) || inPrice < 0)) ||
      (outPrice !== null && (!Number.isFinite(outPrice) || outPrice < 0)) ||
      (caPrice !== null && (!Number.isFinite(caPrice) || caPrice < 0))
    ) {
      setLocalError("Prices must be non-negative numbers (micro-USD per 1M tokens).");
      return;
    }
    const context = contextWindow.trim() ? Math.round(Number(contextWindow)) : null;
    const maxTokens = maxOutput.trim() ? Math.round(Number(maxOutput)) : null;
    if ((context !== null && (!Number.isFinite(context) || context <= 0)) || (maxTokens !== null && (!Number.isFinite(maxTokens) || maxTokens <= 0))) {
      setLocalError("Context window and max output must be positive token counts.");
      return;
    }
    const input: CustomProviderInputDto = {
      id: editingId,
      display_name: displayName.trim(),
      protocol,
      base_url: baseUrl.trim(),
      requires_key: requiresKey,
      api_key: apiKey.trim() || null,
      headers,
      models: modelId.trim()
        ? [
            {
              model_id: modelId.trim(),
              label: modelLabel.trim() || null,
              context_window: context,
              max_output_tokens: maxTokens,
              supports_vision: vision,
              supports_reasoning: reasoning,
              supports_prompt_cache: true,
              reasoning_efforts: null,
              input_price_micro_usd_per_mtok: inPrice === null ? null : Math.round(inPrice),
              output_price_micro_usd_per_mtok: outPrice === null ? null : Math.round(outPrice),
              cached_price_micro_usd_per_mtok: caPrice === null ? null : Math.round(caPrice),
            },
          ]
        : [],
    };
    const result = await upsert.run(input);
    if (result) {
      setNotice(`${result.display_name} saved.`);
      resetForm();
    }
  };

  return (
    <div className="settings-stack settings-stack--lg">
      <section aria-label="Custom endpoint form" className="settings-section">
        <h3 className="settings-section-label">
          {editingId ? "EDIT CUSTOM ENDPOINT" : "ADD CUSTOM ENDPOINT"}
        </h3>
        <div className="settings-form-grid">
          <Input
            label="Display name"
            placeholder="e.g. LiteLLM gateway"
            value={displayName}
            onChange={(event) => setDisplayName(event.target.value)}
          />
          <Select
            label="Protocol"
            options={PROTOCOLS}
            value={protocol}
            onChange={setProtocol}
          />
          <Input
            label="Base URL"
            hint="https:// required unless the host is localhost, 127.0.0.1 or ::1"
            placeholder="https://gateway.example.com/v1"
            value={baseUrl}
            onChange={(event) => setBaseUrl(event.target.value)}
          />
          <div className="settings-inline">
            <Switch
              aria-label="Requires API key"
              checked={requiresKey}
              onChange={setRequiresKey}
            />
            <span className="s-row__desc">Requires an API key (store it in the keychain)</span>
          </div>
          {requiresKey ? (
            <Input
              label="API key (optional when editing)"
              type="password"
              autoComplete="off"
              placeholder="Paste key to store in keychain"
              value={apiKey}
              onChange={(event) => setApiKey(event.target.value)}
            />
          ) : null}
          <Input
            label="Non-secret headers (JSON, optional)"
            placeholder='{"X-Project": "hierarchy"}'
            value={headersText}
            onChange={(event) => setHeadersText(event.target.value)}
          />
          <Input
            label="Manual model id (optional)"
            placeholder="e.g. local-qwen3-coder"
            value={modelId}
            onChange={(event) => setModelId(event.target.value)}
          />
          <Input
            label="Model label"
            placeholder="Optional display label"
            value={modelLabel}
            onChange={(event) => setModelLabel(event.target.value)}
          />
          <Input
            label="Context window"
            placeholder="128000"
            value={contextWindow}
            onChange={(event) => setContextWindow(event.target.value)}
          />
          <Input
            label="Max output tokens"
            placeholder="8192"
            value={maxOutput}
            onChange={(event) => setMaxOutput(event.target.value)}
          />
          <Input
            label="Input price (micro-USD / 1M tokens)"
            placeholder="Optional"
            value={inputPrice}
            onChange={(event) => setInputPrice(event.target.value)}
          />
          <Input
            label="Output price (micro-USD / 1M tokens)"
            placeholder="Optional"
            value={outputPrice}
            onChange={(event) => setOutputPrice(event.target.value)}
          />
          <Input
            label="Cached input price (optional)"
            placeholder="Optional"
            value={cachedPrice}
            onChange={(event) => setCachedPrice(event.target.value)}
          />
          <div className="settings-inline">
            <Switch aria-label="Supports vision" checked={vision} onChange={setVision} />
            <span className="s-row__desc">Vision</span>
          </div>
          <div className="settings-inline">
            <Switch aria-label="Supports reasoning" checked={reasoning} onChange={setReasoning} />
            <span className="s-row__desc">Reasoning</span>
          </div>
        </div>
        {localError ? <Alert tone="warning" title="Check the endpoint" text={localError} /> : null}
        {upsert.error ? <HubErrorAlert error={upsert.error} /> : null}
        {notice ? <Alert tone="success" title="Endpoint saved" text={notice} /> : null}
        <div className="settings-actions">
          <Button tone="primary" size="sm" disabled={upsert.pending} onClick={() => void submit()}>
            {upsert.pending ? "Saving…" : editingId ? "Update endpoint" : "Add endpoint"}
          </Button>
          {editingId ? (
            <Button tone="secondary" size="sm" onClick={resetForm}>
              Cancel edit
            </Button>
          ) : null}
        </div>
      </section>

      <section aria-label="Custom endpoints" className="settings-section">
        <h3 className="settings-section-label">CUSTOM ENDPOINTS ({custom.length})</h3>
        {remove.error ? <HubErrorAlert error={remove.error} /> : null}
        {test.error ? <HubErrorAlert error={test.error} /> : null}
        {refresh.error ? <HubErrorAlert error={refresh.error} /> : null}
        {custom.length === 0 ? (
          <EmptyState
            icon="bolt"
            title="No custom endpoints"
            text="Add an OpenAI-compatible, Anthropic-compatible or Gemini-compatible gateway above."
          />
        ) : (
          <ul className="settings-list">
            {custom.map((provider) => (
              <li key={provider.id} className="s-row s-row--card">
                <div className="s-row__copy">
                  <span className="s-row__title">
                    {provider.display_name} <Tag tone="neutral">{provider.protocol}</Tag>
                  </span>
                  <span className="s-row__desc">{provider.base_url}</span>
                  <span className="s-row__desc">
                    {providerDescription(provider)} · {provider.model_count} model(s)
                  </span>
                  {healthSummary(provider) ? <span className="s-row__desc">{healthSummary(provider)}</span> : null}
                  {probe && probe.providerId === provider.id ? (
                    <Alert
                      tone={probe.result.ok ? "success" : "danger"}
                      title={probe.result.ok ? "Connection OK" : "Connection failed"}
                      text={`${probe.result.message} · ${probe.result.latency_ms} ms`}
                    />
                  ) : null}
                </div>
                <div className="settings-actions">
                  <Button tone="secondary" size="sm" onClick={() => loadForEdit(provider)}>
                    Edit
                  </Button>
                  <Button
                    tone="secondary"
                    size="sm"
                    disabled={test.pending}
                    onClick={async () => {
                      const result = await test.run(provider.id);
                      if (result) setProbe({ providerId: provider.id, result });
                    }}
                  >
                    Test
                  </Button>
                  <Button
                    tone="secondary"
                    size="sm"
                    disabled={refresh.pending}
                    onClick={() => void refresh.run(provider.id)}
                  >
                    Refresh models
                  </Button>
                  <Button
                    tone="danger"
                    size="sm"
                    disabled={remove.pending}
                    onClick={() => void remove.run(provider.id)}
                  >
                    Delete
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function LocalModelsTab({
  workspaceId,
  providers,
}: {
  workspaceId: string;
  providers: ProviderSummaryDto[];
}) {
  const test = useHubMutation((providerId: string) =>
    hub.providerTestConnection(workspaceId, providerId),
  );
  const refresh = useHubMutation((providerId: string) =>
    hub.providerRefreshModels(workspaceId, providerId),
  );
  const [probe, setProbe] = useState<{ providerId: string; result: TestConnectionDto } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const locals = providers.filter((provider) => provider.kind === "local");
  return (
    <div className="settings-stack settings-stack--lg">
      <Alert
        tone="info"
        title="Local runtimes stay on this computer"
        text="Loopback endpoints need no key. Refresh models to load what the runtime serves."
      />
      {test.error ? <HubErrorAlert error={test.error} /> : null}
      {refresh.error ? <HubErrorAlert error={refresh.error} /> : null}
      {notice ? <Alert tone="success" title="Models refreshed" text={notice} /> : null}
      {locals.length === 0 ? (
        <EmptyState icon="box" title="No local runtimes" text="Add a loopback custom endpoint in Custom endpoints." />
      ) : (
        <ul className="settings-list">
          {locals.map((provider) => (
            <li key={provider.id} className="s-row s-row--card settings-provider-row">
              <div className="s-row__copy">
                <span className="s-row__title">
                  {provider.display_name}{" "}
                  {provider.local_only_safe ? <Tag tone="success">Local only safe</Tag> : null}
                </span>
                <span className="s-row__desc">{provider.base_url}</span>
                <span className="s-row__desc">
                  {provider.model_count} model(s) known
                </span>
                {provider.models.length > 0 ? (
                  <span className="s-row__desc">
                    {provider.models.slice(0, 6).map((model) => model.model_id).join(" · ")}
                    {provider.models.length > 6 ? " · …" : ""}
                  </span>
                ) : null}
                {healthSummary(provider) ? <span className="s-row__desc">{healthSummary(provider)}</span> : null}
                {probe && probe.providerId === provider.id ? (
                  <Alert
                    tone={probe.result.ok ? "success" : "danger"}
                    title={probe.result.ok ? "Connection OK" : "Connection failed"}
                    text={`${probe.result.message} · ${probe.result.latency_ms} ms`}
                  />
                ) : null}
              </div>
              <div className="s-row__right">
                <StatusBadge status={provider.connected ? "approved" : "pending"}>
                  {provider.connected ? "Available" : "Offline"}
                </StatusBadge>
                <Button
                  tone="secondary"
                  size="sm"
                  disabled={test.pending}
                  onClick={async () => {
                    const result = await test.run(provider.id);
                    if (result) setProbe({ providerId: provider.id, result });
                  }}
                >
                  {test.pending ? "Testing…" : "Test"}
                </Button>
                <Button
                  tone="primary"
                  size="sm"
                  disabled={refresh.pending}
                  onClick={async () => {
                    setNotice(null);
                    const result = await refresh.run(provider.id);
                    if (result) {
                      setNotice(
                        `${provider.display_name}: ${result.total} model(s) (${result.added} new, ${result.updated} updated).`,
                      );
                    }
                  }}
                >
                  {refresh.pending ? "Refreshing…" : "Refresh models"}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export default function ProvidersPanel({ activeTab = 0 }: { activeTab?: number }) {
  const { available } = useHub();
  const { workspace } = useHubWorkspace();
  const workspaceId = workspace?.id ?? null;
  const providersQuery = useHubQuery(
    "providers",
    () => hub.providerList(workspaceId ?? ""),
    { enabled: available && workspaceId !== null },
  );

  if (!workspaceId) {
    return (
      <Alert
        tone="info"
        title="No workspace selected"
        text="Select a workspace to manage AI providers and accounts."
      />
    );
  }

  const providers = providersQuery.data ?? [];
  return (
    <div className="settings-stack settings-stack--lg">
      {providersQuery.loading && !providersQuery.data ? <LoadingLine label="Loading providers…" /> : null}
      {providersQuery.error ? (
        <HubErrorAlert error={providersQuery.error} onRetry={providersQuery.refresh} />
      ) : null}
      {activeTab === 0 ? <AccountsTab workspaceId={workspaceId} providers={providers} /> : null}
      {activeTab === 1 ? <ApiKeysTab workspaceId={workspaceId} providers={providers} /> : null}
      {activeTab === 2 ? <CustomEndpointsTab workspaceId={workspaceId} providers={providers} /> : null}
      {activeTab >= 3 ? <LocalModelsTab workspaceId={workspaceId} providers={providers} /> : null}
    </div>
  );
}
