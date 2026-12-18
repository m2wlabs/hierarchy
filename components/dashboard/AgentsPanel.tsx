"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import { hub, type AgentTier } from "@/lib/hub/client";
import type { IssuedTokenDto } from "@/lib/hub/bindings/IssuedTokenDto";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";

const TIERS: AgentTier[] = ["worker", "specialist", "reviewer", "leader"];

export default function AgentsPanel() {
  const { available } = useHub();
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available });
  const mcpQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });

  const [name, setName] = useState("");
  const [provider, setProvider] = useState("");
  const [model, setModel] = useState("");
  const [tier, setTier] = useState<AgentTier>("worker");
  const [capabilities, setCapabilities] = useState("");
  const [issued, setIssued] = useState<IssuedTokenDto | null>(null);
  const [copied, setCopied] = useState(false);

  const issue = useHubMutation((input: Parameters<typeof hub.agentTokenIssue>[0]) =>
    hub.agentTokenIssue(input),
  );
  const revoke = useHubMutation((id: string) => hub.agentTokenRevoke(id));

  const submitIssue = async () => {
    setCopied(false);
    const result = await issue.run({
      name: name.trim(),
      provider: provider.trim(),
      model: model.trim(),
      tier,
      declaredCapabilities: capabilities
        .split(",")
        .map((item) => item.trim())
        .filter(Boolean),
    });
    if (result) {
      setIssued(result);
      setName("");
    }
  };

  const mcp = mcpQuery.data;
  const snippet =
    mcp?.url && mcp.running
      ? `claude mcp add --transport http hierarchy ${mcp.url} --header "Authorization: Bearer <agent-token>"`
      : "";

  return (
    <div style={{ display: "grid", gap: 16 }}>
      <section aria-label="MCP server" style={{ display: "grid", gap: 8 }}>
        <h2 className="settings-section-label">MCP server</h2>
        {mcpQuery.loading && !mcp ? <LoadingLine /> : null}
        {mcpQuery.error ? <HubErrorAlert error={mcpQuery.error} onRetry={mcpQuery.refresh} /> : null}
        {mcp ? (
          <Alert
            tone={mcp.running ? "success" : "warning"}
            title={mcp.running ? "MCP server running" : "MCP server stopped"}
            text={
              mcp.running
                ? `Endpoint: ${mcp.url ?? `127.0.0.1:${mcp.port ?? "?"}`}`
                : mcp.error ?? "Start the MCP server to let agents connect."
            }
          />
        ) : null}
        {snippet ? (
          <pre style={{ fontSize: 12, overflowX: "auto", margin: 0 }}>{snippet}</pre>
        ) : null}
      </section>

      <section aria-label="Issue agent token" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">Issue agent token</h2>
        <Input label="Agent name" hint="Required" value={name} onChange={(e) => setName(e.target.value)} />
        <Input label="Provider" hint="For example anthropic" value={provider} onChange={(e) => setProvider(e.target.value)} />
        <Input label="Model" hint="For example claude-sonnet-4-5" value={model} onChange={(e) => setModel(e.target.value)} />
        <Select
          label="Tier"
          options={TIERS.map((item) => item[0].toUpperCase() + item.slice(1))}
          value={tier[0].toUpperCase() + tier.slice(1)}
          onChange={(label) => setTier(label.toLowerCase() as AgentTier)}
        />
        <Input
          label="Declared capabilities"
          hint="Optional, comma separated"
          value={capabilities}
          onChange={(e) => setCapabilities(e.target.value)}
        />
        {issue.error ? <HubErrorAlert error={issue.error} /> : null}
        <div>
          <Button tone="primary" onClick={() => void submitIssue()} disabled={issue.pending}>
            {issue.pending ? "Issuing…" : "Issue token"}
          </Button>
        </div>
        {issued ? (
          <Alert tone="warning" title="Copy this token now">
            <span>This plaintext token is shown once and is not stored by the UI.</span>
            <code style={{ display: "block", wordBreak: "break-all", marginTop: 6 }}>{issued.token}</code>
            <span style={{ display: "inline-block", marginTop: 8 }}>
              <Button
                tone="secondary"
                size="sm"
                onClick={() => {
                  void navigator.clipboard?.writeText(issued.token).then(
                    () => setCopied(true),
                    () => setCopied(false),
                  );
                }}
              >
                {copied ? "Copied" : "Copy token"}
              </Button>{" "}
              <Button tone="ghost" size="sm" onClick={() => setIssued(null)}>
                Hide token
              </Button>
            </span>
          </Alert>
        ) : null}
      </section>

      <section aria-label="Agents" style={{ display: "grid", gap: 8 }}>
        <h2 className="settings-section-label">Agents</h2>
        {agentsQuery.loading && !agentsQuery.data ? <LoadingLine /> : null}
        {agentsQuery.error ? <HubErrorAlert error={agentsQuery.error} onRetry={agentsQuery.refresh} /> : null}
        {revoke.error ? <HubErrorAlert error={revoke.error} /> : null}
        {(agentsQuery.data ?? []).length === 0 && !agentsQuery.loading ? (
          <EmptyState icon="box" title="No agents yet" text="Issue a token to register the first agent." />
        ) : (
          <ul style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: 6 }}>
            {(agentsQuery.data ?? []).map((agent) => (
              <li key={agent.id} className="s-row s-row--line">
                <div className="s-row__copy">
                  <span className="s-row__title">
                    {agent.name} · {agent.tier}
                  </span>
                  <span className="s-row__desc">
                    {agent.provider} / {agent.model} · {agent.status} · trust {agent.trust_state}
                  </span>
                </div>
                <Button
                  tone="danger"
                  size="sm"
                  disabled={revoke.pending || agent.status === "revoked"}
                  onClick={() => void revoke.run(agent.id)}
                >
                  Revoke
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
