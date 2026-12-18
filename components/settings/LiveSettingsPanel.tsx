"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import StatusBadge from "@/components/ui/StatusBadge";
import Switch from "@/components/ui/Switch";
import Tabs from "@/components/ui/Tabs";
import AgentsPanel from "@/components/dashboard/AgentsPanel";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import HierarchySettingsPanel from "@/components/settings/HierarchySettingsPanel";
import ModelPanel from "@/components/settings/ModelPanel";
import ProvidersPanel from "@/components/settings/ProvidersPanel";
import ReviewPolicyForm from "@/components/settings/ReviewPolicyForm";
import type { SettingsScreenId } from "@/components/settings/settingsData";
import type { BudgetDto } from "@/lib/hub/bindings/BudgetDto";
import type { PriceRowDto } from "@/lib/hub/bindings/PriceRowDto";
import { hub, type EscalationAction, type SettingsScope } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import { APP_THEME_OPTIONS, type AppTheme } from "@/lib/theme";

type SettingKind = "number" | "json" | "string";

function parseSettingText(
  text: string,
  kind: SettingKind,
): { ok: true; value: unknown } | { ok: false; error: string } {
  if (kind === "number") {
    const value = Number(text);
    if (text.trim() === "" || !Number.isFinite(value)) {
      return { ok: false, error: "Enter a number." };
    }
    return { ok: true, value };
  }
  if (kind === "json") {
    try {
      return { ok: true, value: JSON.parse(text) };
    } catch {
      return { ok: false, error: "Enter valid JSON." };
    }
  }
  return { ok: true, value: text };
}

function SettingFieldEditor({
  initialText,
  kind,
  pending,
  onSave,
}: {
  initialText: string;
  kind: SettingKind;
  pending: boolean;
  onSave: (value: unknown) => Promise<boolean>;
}) {
  const [text, setText] = useState(initialText);
  const [parseError, setParseError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  const submit = async () => {
    setParseError(null);
    setSaved(false);
    const parsed = parseSettingText(text, kind);
    if (!parsed.ok) {
      setParseError(parsed.error);
      return;
    }
    if (await onSave(parsed.value)) setSaved(true);
  };

  return (
    <div className="settings-field-editor">
      <div className="settings-field-editor__line">
        <Input
          label="Value"
          hint=""
          placeholder="value"
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        <Button tone="secondary" size="sm" disabled={pending} onClick={() => void submit()}>
          Save
        </Button>
      </div>
      {parseError ? <Alert tone="warning" title="Check the value" text={parseError} /> : null}
      {saved ? <Alert tone="success" title="Setting saved" text="The Hub stored the new value." /> : null}
    </div>
  );
}

function SettingField({
  scope,
  scopeId,
  settingKey,
  label,
  hint,
  kind,
}: {
  scope: SettingsScope;
  scopeId: string | null;
  settingKey: string;
  label: string;
  hint: string;
  kind: SettingKind;
}) {
  const { available } = useHub();
  const key = `settings:${scope}:${scopeId ?? "null"}:${settingKey}`;
  const query = useHubQuery(key, () => hub.settingsGet(scope, scopeId, settingKey), {
    enabled: available,
  });
  const save = useHubMutation(async (value: unknown) => {
    await hub.settingsSet(scope, scopeId, settingKey, value);
    return true;
  });

  const initialText =
    query.data !== undefined && query.data !== null
      ? kind === "json"
        ? JSON.stringify(query.data)
        : String(query.data)
      : "";

  return (
    <div className="s-row s-row--line settings-field-row">
      <div className="s-row__copy">
        <span className="s-row__title">{label}</span>
        <span className="s-row__desc">{hint}</span>
        <span className="s-row__desc">
          Current: {query.data === null || query.data === undefined ? "default" : JSON.stringify(query.data)}
        </span>
        {query.loading && query.data === undefined ? <LoadingLine label="Loading setting…" /> : null}
        {query.error ? <HubErrorAlert error={query.error} onRetry={query.refresh} /> : null}
        {save.error ? <HubErrorAlert error={save.error} /> : null}
      </div>
      {query.data !== undefined ? (
        <SettingFieldEditor
          key={settingKey}
          initialText={initialText}
          kind={kind}
          pending={save.pending}
          onSave={async (value) => (await save.run(value)) === true}
        />
      ) : query.loading || query.error ? null : (
        <SettingFieldEditor
          key={settingKey}
          initialText=""
          kind={kind}
          pending={save.pending}
          onSave={async (value) => (await save.run(value)) === true}
        />
      )}
    </div>
  );
}

function ProjectBudgetForm({
  projectId,
  existing,
}: {
  projectId: string;
  existing: BudgetDto | undefined;
}) {
  const save = useHubMutation((input: Parameters<typeof hub.budgetSet>[0]) =>
    hub.budgetSet(input),
  );
  const [costLimit, setCostLimit] = useState(existing?.cost_limit_micro_usd?.toString() ?? "");
  const [tokenLimit, setTokenLimit] = useState(existing?.token_limit?.toString() ?? "");
  const [warn, setWarn] = useState(String(existing?.warn_threshold_pct ?? 80));
  const [action, setAction] = useState(existing?.over_limit_action ?? "pause_project");

  const submit = async () => {
    await save.run({
      id: existing?.id ?? null,
      scope: "project",
      scope_id: projectId,
      token_limit: tokenLimit.trim() === "" ? null : Number(tokenLimit),
      cost_limit_micro_usd: costLimit.trim() === "" ? null : Number(costLimit),
      warn_threshold_pct: Number(warn),
      over_limit_action: action,
    });
  };

  const actionLabel = (value: string) =>
    value === "pause_task" ? "Pause task" : value === "pause_project" ? "Pause project" : "Notify only";

  return (
    <div className="settings-budget-form">
      <Input
        label="Token limit"
        hint="Optional; empty means no token cap"
        value={tokenLimit}
        onChange={(event) => setTokenLimit(event.target.value)}
      />
      <Input
        label="Cost limit (micro-USD)"
        hint="Optional; 1 USD = 1,000,000 micro-USD"
        value={costLimit}
        onChange={(event) => setCostLimit(event.target.value)}
      />
      <Input
        label="Warn threshold %"
        hint="1 to 100"
        value={warn}
        onChange={(event) => setWarn(event.target.value)}
      />
      <Select
        label="Over-limit action"
        options={["pause_task", "pause_project", "notify"]}
        value={action}
        onChange={setAction}
      />
      <p className="s-row__desc">Selected action: {actionLabel(action)}</p>
      {save.error ? <HubErrorAlert error={save.error} /> : null}
      {save.pending ? <LoadingLine label="Saving budget…" /> : null}
      <div>
        <Button tone="primary" size="sm" disabled={save.pending} onClick={() => void submit()}>
          Save budget
        </Button>
      </div>
    </div>
  );
}

function ProjectBudgetEditor({ projectId }: { projectId: string }) {
  const { available } = useHub();
  const budgetsQuery = useHubQuery("budgets", () => hub.budgetList(), { enabled: available });
  const metersQuery = useHubQuery("costMeters", () => hub.costMeters(), { enabled: available });

  const existing = (budgetsQuery.data ?? []).find(
    (item) => item.scope === "project" && item.scope_id === projectId,
  );
  const meter = (metersQuery.data ?? []).find(
    (item) => item.budget.scope === "project" && item.budget.scope_id === projectId,
  );

  return (
    <section aria-label="Project budget" className="settings-section">
      <h3 className="settings-section-label">PROJECT BUDGET</h3>
      {budgetsQuery.loading && !budgetsQuery.data ? <LoadingLine /> : null}
      {budgetsQuery.error ? <HubErrorAlert error={budgetsQuery.error} onRetry={budgetsQuery.refresh} /> : null}
      {metersQuery.error ? <HubErrorAlert error={metersQuery.error} onRetry={metersQuery.refresh} /> : null}
      {meter ? (
        <p className="s-row__desc">
          Used {meter.used_tokens} tokens · {meter.used_cost_micro_usd} micro-USD.
        </p>
      ) : null}
      {budgetsQuery.data !== undefined ? (
        <ProjectBudgetForm
          key={`${projectId}:${existing?.id ?? "new"}`}
          projectId={projectId}
          existing={existing}
        />
      ) : null}
    </section>
  );
}

function UsageMetersOverview() {
  const { available } = useHub();
  const metersQuery = useHubQuery("costMeters", () => hub.costMeters(), { enabled: available });
  const meters = metersQuery.data ?? [];

  return (
    <section aria-label="Live usage meters" className="settings-section">
      <h3 className="settings-section-label">LIVE COST METERS</h3>
      {metersQuery.loading && !metersQuery.data ? <LoadingLine label="Loading meters…" /> : null}
      {metersQuery.error ? <HubErrorAlert error={metersQuery.error} onRetry={metersQuery.refresh} /> : null}
      {!metersQuery.loading && meters.length === 0 ? (
        <EmptyState
          icon="chart-bar"
          title="No active budget meters"
          text="Configure a budget in the Budgets tab to track token and micro-USD spend per project or stage."
        />
      ) : (
        <ul className="settings-list">
          {meters.map((meter) => (
            <li key={meter.budget.id} className="s-row s-row--card">
              <div className="s-row__copy">
                <span className="s-row__title">
                  {meter.budget.scope} · {meter.budget.scope_id.slice(0, 8)}
                </span>
                <span className="s-row__desc">
                  Tokens: {meter.used_tokens.toLocaleString()}
                  {meter.budget.token_limit ? ` / ${meter.budget.token_limit.toLocaleString()}` : " (unlimited)"}
                  {" · "}Cost: ${(meter.used_cost_micro_usd / 1_000_000).toFixed(4)}
                  {meter.budget.cost_limit_micro_usd
                    ? ` / $${(meter.budget.cost_limit_micro_usd / 1_000_000).toFixed(2)}`
                    : ""}
                </span>
              </div>
              <StatusBadge status={meter.budget.over_limit_action === "notify" ? "in-progress" : "approved"}>
                {meter.budget.over_limit_action.replace(/_/g, " ")}
              </StatusBadge>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function PriceTablePanel() {
  const { available } = useHub();
  const pricesQuery = useHubQuery("priceTable", () => hub.priceTableList(), { enabled: available });
  const savePrice = useHubMutation(async (row: PriceRowDto) => {
    await hub.priceTableSet(row);
    pricesQuery.refresh();
    return true;
  });

  const [provider, setProvider] = useState("anthropic");
  const [model, setModel] = useState("");
  const [inputRate, setInputRate] = useState("3000000");
  const [outputRate, setOutputRate] = useState("15000000");
  const [cachedRate, setCachedRate] = useState("");
  const [localError, setLocalError] = useState<string | null>(null);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);

  const submit = async () => {
    setLocalError(null);
    setSavedMsg(null);
    if (!provider.trim() || !model.trim()) {
      setLocalError("Provider and model are required.");
      return;
    }
    const inVal = Number(inputRate);
    const outVal = Number(outputRate);
    if (!Number.isFinite(inVal) || !Number.isFinite(outVal) || inVal < 0 || outVal < 0) {
      setLocalError("Rates must be valid non-negative numbers (micro-USD per 1M tokens).");
      return;
    }
    const cachedVal = cachedRate.trim() ? Number(cachedRate) : null;
    if (cachedVal !== null && (!Number.isFinite(cachedVal) || cachedVal < 0)) {
      setLocalError("Cached rate must be a valid non-negative number.");
      return;
    }
    const ok = await savePrice.run({
      provider: provider.trim(),
      model: model.trim(),
      input_micro_usd_per_mtok: Math.round(inVal),
      output_micro_usd_per_mtok: Math.round(outVal),
      cached_input_micro_usd_per_mtok: cachedVal === null ? null : Math.round(cachedVal),
      effective_from: Date.now(),
    });
    if (ok) {
      setSavedMsg(`Saved rate for ${provider.trim()} / ${model.trim()}.`);
      setModel("");
    }
  };

  const rows = pricesQuery.data ?? [];

  return (
    <div className="settings-stack settings-stack--lg">
      <section aria-label="Add model rate" className="settings-section">
        <h3 className="settings-section-label">ADD OR UPDATE MODEL RATE</h3>
        <div className="settings-form-grid">
          <Input label="Provider" placeholder="anthropic" value={provider} onChange={(e) => setProvider(e.target.value)} />
          <Input label="Model" placeholder="claude-sonnet-4-5" value={model} onChange={(e) => setModel(e.target.value)} />
          <Input
            label="Input (micro-USD / 1M tokens)"
            hint="1 USD = 1,000,000 micro-USD"
            value={inputRate}
            onChange={(e) => setInputRate(e.target.value)}
          />
          <Input
            label="Output (micro-USD / 1M tokens)"
            hint="1 USD = 1,000,000 micro-USD"
            value={outputRate}
            onChange={(e) => setOutputRate(e.target.value)}
          />
          <Input
            label="Cached input (optional)"
            placeholder="300000"
            value={cachedRate}
            onChange={(e) => setCachedRate(e.target.value)}
          />
        </div>
        {localError ? <Alert tone="warning" title="Check the rate" text={localError} /> : null}
        {savePrice.error ? <HubErrorAlert error={savePrice.error} /> : null}
        {savedMsg ? <Alert tone="success" title="Rate saved" text={savedMsg} /> : null}
        <div>
          <Button tone="primary" size="sm" disabled={savePrice.pending} onClick={() => void submit()}>
            {savePrice.pending ? "Saving…" : "Save model rate"}
          </Button>
        </div>
      </section>

      <section aria-label="Configured price table" className="settings-section">
        <h3 className="settings-section-label">PRICE TABLE ({rows.length})</h3>
        {pricesQuery.loading && !pricesQuery.data ? <LoadingLine label="Loading price table…" /> : null}
        {pricesQuery.error ? <HubErrorAlert error={pricesQuery.error} onRetry={pricesQuery.refresh} /> : null}
        {rows.length === 0 && !pricesQuery.loading ? (
          <EmptyState icon="chart-bar" title="No model rates configured" text="Add rates above so local cost guards can estimate spend." />
        ) : (
          <ul className="settings-list">
            {rows.map((row) => (
              <li key={`${row.provider}:${row.model}:${row.effective_from}`} className="s-row s-row--line">
                <div className="s-row__copy">
                  <span className="s-row__title">
                    {row.provider} / {row.model}
                  </span>
                  <span className="s-row__desc">
                    In: ${(row.input_micro_usd_per_mtok / 1_000_000).toFixed(2)}/M · Out: $
                    {(row.output_micro_usd_per_mtok / 1_000_000).toFixed(2)}/M
                    {row.cached_input_micro_usd_per_mtok !== null
                      ? ` · Cached: $${(row.cached_input_micro_usd_per_mtok / 1_000_000).toFixed(2)}/M`
                      : ""}
                  </span>
                </div>
                <Button
                  tone="ghost"
                  size="sm"
                  onClick={() => {
                    setProvider(row.provider);
                    setModel(row.model);
                    setInputRate(String(row.input_micro_usd_per_mtok));
                    setOutputRate(String(row.output_micro_usd_per_mtok));
                    setCachedRate(
                      row.cached_input_micro_usd_per_mtok === null
                        ? ""
                        : String(row.cached_input_micro_usd_per_mtok),
                    );
                  }}
                >
                  Edit
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function McpControlPanel() {
  const { available } = useHub();
  const statusQuery = useHubQuery("mcp", () => hub.mcpStatus(), { enabled: available });
  const start = useHubMutation(() => hub.mcpStart());
  const stop = useHubMutation(() => hub.mcpStop());
  const [copied, setCopied] = useState(false);

  const mcp = statusQuery.data;
  const running = mcp?.running ?? false;
  const configSnippet = mcp?.url
    ? JSON.stringify(
        {
          mcpServers: {
            hierarchy: {
              url: mcp.url,
              headers: { Authorization: "Bearer <agent-token>" },
            },
          },
        },
        null,
        2,
      )
    : "";

  return (
    <div className="settings-stack settings-stack--lg">
      {statusQuery.loading && !mcp ? <LoadingLine label="Checking MCP server…" /> : null}
      {statusQuery.error ? <HubErrorAlert error={statusQuery.error} onRetry={statusQuery.refresh} /> : null}
      {start.error ? <HubErrorAlert error={start.error} /> : null}
      {stop.error ? <HubErrorAlert error={stop.error} /> : null}
      <div className="s-row s-row--card">
        <div className="s-row__copy">
          <span className="s-row__title">Loopback MCP server</span>
          <span className="s-row__desc">
            {running
              ? `Listening on ${mcp?.url ?? `127.0.0.1:${mcp?.port ?? "?"}`}`
              : mcp?.error ?? "Stopped. Toggle on to accept agent connections."}
          </span>
        </div>
        <div className="s-row__right">
          <StatusBadge status={running ? "approved" : "pending"}>{running ? "Running" : "Stopped"}</StatusBadge>
          <Switch
            aria-label="Enable MCP server"
            checked={running}
            disabled={start.pending || stop.pending || !mcp}
            onChange={(enabled) => {
              void (enabled ? start.run() : stop.run()).then(() => statusQuery.refresh());
            }}
          />
        </div>
      </div>

      <SettingField
        scope="computer"
        scopeId={null}
        settingKey="hub.port"
        label="MCP loopback port"
        hint="0 picks a free port automatically; restart server after changing."
        kind="number"
      />

      {configSnippet ? (
        <section className="settings-section">
          <h3 className="settings-section-label">CLIENT CONFIG SNIPPET</h3>
          <pre className="evidence-detail__preview">{configSnippet}</pre>
          <div>
            <Button
              tone="secondary"
              size="sm"
              onClick={() => {
                void navigator.clipboard?.writeText(configSnippet).then(() => setCopied(true));
              }}
            >
              {copied ? "Copied JSON" : "Copy MCP JSON"}
            </Button>
          </div>
        </section>
      ) : null}
    </div>
  );
}

function DiagnosticsAndSecurityPanel({ showRecovery }: { showRecovery: boolean }) {
  const integrity = useHubMutation(() => hub.dbIntegrityCheck());
  const recovery = useHubMutation(() => hub.recoveryRun());
  const auditVerify = useHubMutation(() => hub.auditVerify());
  const vaultVerify = useHubMutation(() => hub.vaultVerify());

  const [integrityResult, setIntegrityResult] = useState<Awaited<ReturnType<typeof hub.dbIntegrityCheck>> | null>(null);
  const [recoveryResult, setRecoveryResult] = useState<Awaited<ReturnType<typeof hub.recoveryRun>> | null>(null);
  const [auditResult, setAuditResult] = useState<Awaited<ReturnType<typeof hub.auditVerify>> | null>(null);
  const [vaultResult, setVaultResult] = useState<Awaited<ReturnType<typeof hub.vaultVerify>> | null>(null);

  return (
    <div className="settings-stack settings-stack--lg">
      <div className="s-row s-row--line">
        <div className="s-row__copy">
          <span className="s-row__title">Evidence vault integrity</span>
          <span className="s-row__desc">Recompute AES-256-GCM / SHA-256 checksums for every stored artifact.</span>
        </div>
        <Button
          tone="secondary"
          size="sm"
          disabled={vaultVerify.pending}
          onClick={async () => {
            const res = await vaultVerify.run();
            if (res) setVaultResult(res);
          }}
        >
          {vaultVerify.pending ? "Verifying…" : "Verify vault"}
        </Button>
      </div>
      {vaultVerify.error ? <HubErrorAlert error={vaultVerify.error} /> : null}
      {vaultResult ? (
        <Alert
          tone={vaultResult.ok ? "success" : "danger"}
          title={vaultResult.ok ? "Vault verified" : "Vault corruption detected"}
          text={`${vaultResult.checked} checked · ${vaultResult.corrupt.length} corrupt · ${vaultResult.missing.length} missing`}
        />
      ) : null}

      <div className="s-row s-row--line">
        <div className="s-row__copy">
          <span className="s-row__title">Audit log hash chain</span>
          <span className="s-row__desc">Verify every append-only audit entry links cleanly to the previous hash.</span>
        </div>
        <Button
          tone="secondary"
          size="sm"
          disabled={auditVerify.pending}
          onClick={async () => {
            const res = await auditVerify.run();
            if (res) setAuditResult(res);
          }}
        >
          {auditVerify.pending ? "Checking…" : "Verify chain"}
        </Button>
      </div>
      {auditVerify.error ? <HubErrorAlert error={auditVerify.error} /> : null}
      {auditResult ? (
        <Alert
          tone={auditResult.ok ? "success" : "danger"}
          title={auditResult.ok ? "Hash chain valid" : "Audit chain mismatch"}
          text={`Checked ${auditResult.checked} record(s).`}
        />
      ) : null}

      {showRecovery ? (
        <>
          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">SQLCipher database integrity</span>
              <span className="s-row__desc">Run PRAGMA integrity_check, foreign keys, and task state consistency.</span>
            </div>
            <Button
              tone="secondary"
              size="sm"
              disabled={integrity.pending}
              onClick={async () => {
                const res = await integrity.run();
                if (res) setIntegrityResult(res);
              }}
            >
              {integrity.pending ? "Running…" : "Check DB"}
            </Button>
          </div>
          {integrity.error ? <HubErrorAlert error={integrity.error} /> : null}
          {integrityResult ? (
            <Alert
              tone={integrityResult.ok ? "success" : "danger"}
              title={integrityResult.ok ? "Database healthy" : "Integrity issues found"}
              text={`Inconsistent tasks: ${integrityResult.inconsistent_tasks.length} · Foreign keys: ${integrityResult.foreign_keys.length}`}
            />
          ) : null}

          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Crash recovery sweep</span>
              <span className="s-row__desc">Reclaim expired leases, clean orphan worktrees, and retry failed merges.</span>
            </div>
            <Button
              tone="secondary"
              size="sm"
              disabled={recovery.pending}
              onClick={async () => {
                const res = await recovery.run();
                if (res) setRecoveryResult(res);
              }}
            >
              {recovery.pending ? "Recovering…" : "Run recovery"}
            </Button>
          </div>
          {recovery.error ? <HubErrorAlert error={recovery.error} /> : null}
          {recoveryResult ? (
            <Alert
              tone="info"
              title="Recovery complete"
              text={`Expired leases: ${recoveryResult.expired_leases.length} · Orphan worktrees: ${recoveryResult.orphan_worktrees.length} · Merge retries: ${recoveryResult.merge_retries.length}`}
            />
          ) : null}
        </>
      ) : null}
    </div>
  );
}

function ActiveSessionsAndEscalationsPanel({ projectId }: { projectId: string | null }) {
  const { available } = useHub();
  const tasksQuery = useHubQuery(`tasks:${projectId ?? "none"}`, () => hub.taskList({ projectId: projectId ?? undefined }), {
    enabled: available && projectId !== null,
  });
  const escalationsQuery = useHubQuery("escalations", () => hub.escalationList(), { enabled: available });
  const forceRelease = useHubMutation((taskId: string) => hub.taskForceRelease(taskId));
  const resumeTask = useHubMutation((taskId: string) => hub.taskResume(taskId));
  const resolveEscalation = useHubMutation((id: string, action: EscalationAction, note?: string) =>
    hub.escalationResolve(id, action, note),
  );

  const [actionChoice, setActionChoice] = useState<EscalationAction>("reset_counter");
  const [note, setNote] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const activeTasks = (tasksQuery.data ?? []).filter(
    (t) => t.state === "claimed" || t.state === "in_progress" || t.state === "blocked",
  );
  const openEscalations = (escalationsQuery.data ?? []).filter((e) => e.status === "open");

  return (
    <div className="settings-stack settings-stack--lg">
      {notice ? <Alert tone="success" title="Action completed" text={notice} /> : null}
      {forceRelease.error ? <HubErrorAlert error={forceRelease.error} /> : null}
      {resumeTask.error ? <HubErrorAlert error={resumeTask.error} /> : null}
      {resolveEscalation.error ? <HubErrorAlert error={resolveEscalation.error} /> : null}

      <section className="settings-section">
        <h3 className="settings-section-label">ACTIVE LEASES & BLOCKED TASKS ({activeTasks.length})</h3>
        {tasksQuery.loading && !tasksQuery.data ? <LoadingLine label="Loading tasks…" /> : null}
        {activeTasks.length === 0 ? (
          <p className="s-row__desc">No claimed, in-progress, or blocked tasks in the active project.</p>
        ) : (
          <ul className="settings-list">
            {activeTasks.map((task) => (
              <li key={task.id} className="s-row s-row--line">
                <div className="s-row__copy">
                  <span className="s-row__title">{task.title}</span>
                  <span className="s-row__desc">
                    {task.id.slice(0, 8)} · {task.state} · agent {task.assigned_agent_id ?? "unassigned"}
                    {task.block_reason ? ` · ${task.block_reason}` : ""}
                  </span>
                </div>
                <div className="settings-actions">
                  {task.state === "blocked" ? (
                    <Button
                      tone="primary"
                      size="sm"
                      disabled={resumeTask.pending}
                      onClick={async () => {
                        const res = await resumeTask.run(task.id);
                        if (res) {
                          setNotice(`Resumed task ${task.id.slice(0, 8)}.`);
                          tasksQuery.refresh();
                        }
                      }}
                    >
                      Resume
                    </Button>
                  ) : (
                    <Button
                      tone="danger"
                      size="sm"
                      disabled={forceRelease.pending}
                      onClick={async () => {
                        const res = await forceRelease.run(task.id);
                        if (res) {
                          setNotice(`Force-released lease on ${task.id.slice(0, 8)}.`);
                          tasksQuery.refresh();
                        }
                      }}
                    >
                      Force release
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="settings-section">
        <h3 className="settings-section-label">OPEN ESCALATIONS ({openEscalations.length})</h3>
        {openEscalations.length === 0 ? (
          <p className="s-row__desc">No open escalations right now.</p>
        ) : (
          <>
            <div className="settings-form-grid">
              <Select
                label="Resolution action"
                options={[
                  "reset_counter",
                  "reassign",
                  "amend_feedback",
                  "send_back_with_guidance",
                  "cancel_hold",
                ]}
                value={actionChoice}
                onChange={(val) => setActionChoice(val as EscalationAction)}
              />
              <Input
                label="Resolution note"
                placeholder="Guidance for the agent…"
                value={note}
                onChange={(e) => setNote(e.target.value)}
              />
            </div>
            <ul className="settings-list">
              {openEscalations.map((esc) => (
                <li key={esc.id} className="s-row s-row--card">
                  <div className="s-row__copy">
                    <span className="s-row__title">
                      Task {esc.task_id.slice(0, 8)} · level {esc.level}
                    </span>
                    <span className="s-row__desc">{esc.reason ?? "Escalated for intervention."}</span>
                  </div>
                  <Button
                    tone="primary"
                    size="sm"
                    disabled={resolveEscalation.pending}
                    onClick={async () => {
                      const res = await resolveEscalation.run(esc.id, actionChoice, note.trim() || undefined);
                      if (res) {
                        setNotice(`Resolved escalation on ${esc.task_id.slice(0, 8)}.`);
                        setNote("");
                        escalationsQuery.refresh();
                        tasksQuery.refresh();
                      }
                    }}
                  >
                    Resolve
                  </Button>
                </li>
              ))}
            </ul>
          </>
        )}
      </section>
    </div>
  );
}

function MemoryToggle({
  workspaceId,
  settingKey,
  label,
  hint,
  fallback,
}: {
  workspaceId: string;
  settingKey: string;
  label: string;
  hint: string;
  fallback: boolean;
}) {
  const { available } = useHub();
  const queryKey = `settings:workspace:${workspaceId}:${settingKey}`;
  const query = useHubQuery(queryKey, () => hub.settingsGet("workspace", workspaceId, settingKey), {
    enabled: available,
  });
  const save = useHubMutation(async (checked: boolean) => {
    await hub.settingsSet("workspace", workspaceId, settingKey, checked);
    return checked;
  });
  const value = typeof query.data === "boolean" ? query.data : fallback;
  return (
    <div className="s-row s-row--line">
      <div className="s-row__copy">
        <span className="s-row__title">{label}</span>
        <span className="s-row__desc">{hint}</span>
        {query.error ? <HubErrorAlert error={query.error} onRetry={query.refresh} /> : null}
        {save.error ? <HubErrorAlert error={save.error} /> : null}
      </div>
      <div className="s-row__right">
        <Switch
          aria-label={label}
          checked={value}
          disabled={save.pending || (query.loading && query.data === undefined)}
          onChange={(checked) => {
            void save.run(checked).then((result) => {
              if (result !== null) query.refresh();
            });
          }}
        />
      </div>
    </div>
  );
}

function MemoryContextPanel({ activeTab }: { activeTab: number }) {
  const { workspace } = useHubWorkspace();
  if (!workspace) {
    return (
      <Alert
        tone="info"
        title="No workspace selected"
        text="Select a workspace to edit shared memory settings."
      />
    );
  }
  if (activeTab === 0) {
    return (
      <div className="settings-stack settings-stack--lg">
        <section className="settings-section" aria-label="Persistent memory">
          <h3 className="settings-section-label">PERSISTENT MEMORY</h3>
          <MemoryToggle
            workspaceId={workspace.id}
            settingKey="memory.shared"
            label="Shared memory"
            hint="Share durable memory across all projects in this workspace."
            fallback
          />
          <MemoryToggle
            workspaceId={workspace.id}
            settingKey="memory.auto_extract"
            label="Auto-extract lessons"
            hint="Extract a lesson after each approved task (deduplicated per task)."
            fallback
          />
          <MemoryToggle
            workspaceId={workspace.id}
            settingKey="memory.user_profile"
            label="User profile"
            hint="Let agents read your stated preferences in every chat."
            fallback
          />
          <SettingField
            scope="workspace"
            scopeId={workspace.id}
            settingKey="memory.budget_chars"
            label="Memory budget (characters)"
            hint="Maximum size of the shared memory index per project (default 8000)"
            kind="number"
          />
        </section>
      </div>
    );
  }
  return (
    <Alert
      tone="info"
      title="Context settings use the workspace defaults"
      text="Only the Persistent memory tab stores live Hub settings in this build."
    />
  );
}

function AppearancePanel({ activeTab }: { activeTab: number }) {
  const { theme, setTheme } = useHub();
  const saveTheme = useHubMutation((next: AppTheme) => setTheme(next));
  const themeIndex = theme === "dark" ? 1 : 0;

  return (
    <div className="settings-stack settings-stack--lg">
      <section className="settings-section" aria-label="Application theme">
        {activeTab === 1 ? <h3 className="settings-section-label">APPLICATION THEME</h3> : null}
        <div className="s-row s-row--line settings-theme-row">
          <div className="s-row__copy">
            <span className="s-row__title">Application theme</span>
            <span className="s-row__desc">
              Applies to the whole app on this computer. Dark Blueprint is a separate System Canvas
              setting.
            </span>
          </div>
          <div className="s-row__right">
            <Tabs
              size="sm"
              items={APP_THEME_OPTIONS.map((option) => option.label)}
              value={themeIndex}
              onChange={(index) => {
                const next = APP_THEME_OPTIONS[index]?.value;
                if (next && next !== theme && !saveTheme.pending) void saveTheme.run(next);
              }}
              ariaLabel="Application theme"
            />
          </div>
        </div>
        {saveTheme.error ? <HubErrorAlert error={saveTheme.error} /> : null}
      </section>
    </div>
  );
}

export default function LiveSettingsPanel({
  screen,
  activeTab = 0,
}: {
  screen: SettingsScreenId;
  activeTab?: number;
}) {
  const { available } = useHub();
  const { project, workspace } = useHubWorkspace();
  const projectId = project?.id ?? null;

  const pauseProject = useHubMutation(() => hub.projectPause(projectId ?? "", "Emergency stop from Settings"));
  const resumeProject = useHubMutation(() => hub.projectResume(projectId ?? ""));

  if (!available) return null;

  if (screen === "hierarchy") {
    return <HierarchySettingsPanel activeTab={activeTab} />;
  }

  if (screen === "providers") {
    return <ProvidersPanel activeTab={activeTab} />;
  }

  if (screen === "model") {
    return <ModelPanel activeTab={activeTab} />;
  }

  if (screen === "appearance" && (activeTab === 0 || activeTab === 1)) {
    return <AppearancePanel activeTab={activeTab} />;
  }

  if (screen === "memory-context") {
    return <MemoryContextPanel activeTab={activeTab} />;
  }

  if (screen === "workspace") {
    return (
      <div className="settings-stack">
        <h2 className="settings-section-label">
          {activeTab === 1 ? "GIT & WORKTREES" : "PROJECT & VERIFICATION"}
        </h2>
        {activeTab === 1 ? (
          <SettingField
            scope="computer"
            scopeId={null}
            settingKey="git.branch_prefix"
            label="Git branch prefix"
            hint="Prefix for task branches (default hierarchy)"
            kind="string"
          />
        ) : (
          <>
            {projectId ? (
              <>
                <SettingField
                  scope="project"
                  scopeId={projectId}
                  settingKey="project.verify_command"
                  label="Verify command"
                  hint='JSON argv list, for example ["cargo","test","--workspace"]'
                  kind="json"
                />
                <SettingField
                  scope="project"
                  scopeId={projectId}
                  settingKey="project.verify_command_timeout_seconds"
                  label="Verify command timeout (seconds)"
                  hint="Default 120"
                  kind="number"
                />
              </>
            ) : (
              <Alert
                tone="info"
                title="No project selected"
                text="Create or select a project to edit project settings."
              />
            )}
            <SettingField
              scope="computer"
              scopeId={null}
              settingKey="git.branch_prefix"
              label="Git branch prefix"
              hint="Prefix for task branches (default hierarchy)"
              kind="string"
            />
          </>
        )}
      </div>
    );
  }

  if (screen === "safety") {
    return (
      <div className="settings-stack settings-stack--lg">
        {activeTab === 0 ? (
          <>
            {project ? (
              <div className="s-row s-row--card">
                <div className="s-row__copy">
                  <span className="s-row__title">Emergency stop · {project.name}</span>
                  <span className="s-row__desc">
                    {project.status === "paused"
                      ? `Project is paused${project.paused_reason ? ` (${project.paused_reason})` : ""}.`
                      : "Pause all task execution on this project immediately. Audited."}
                  </span>
                </div>
                <Button
                  tone={project.status === "paused" ? "primary" : "danger"}
                  size="sm"
                  disabled={pauseProject.pending || resumeProject.pending}
                  onClick={() =>
                    void (project.status === "paused" ? resumeProject.run() : pauseProject.run())
                  }
                >
                  {project.status === "paused" ? "Resume project" : "Pause project"}
                </Button>
              </div>
            ) : null}
            {pauseProject.error ? <HubErrorAlert error={pauseProject.error} /> : null}
            {resumeProject.error ? <HubErrorAlert error={resumeProject.error} /> : null}
            <SettingField
              scope="computer"
              scopeId={null}
              settingKey="agents.validation_failure_threshold"
              label="Validation failure escalation threshold"
              hint="Failed validation loops before escalation (default 5)"
              kind="number"
            />
            <SettingField
              scope="computer"
              scopeId={null}
              settingKey="escalation.leader_timeout_minutes"
              label="Leader escalation timeout (minutes)"
              hint="Default 60"
              kind="number"
            />
            <SettingField
              scope="computer"
              scopeId={null}
              settingKey="hooks.evaluation_budget_ms"
              label="Hook evaluation budget (ms)"
              hint="Default 250"
              kind="number"
            />
          </>
        ) : null}
        {projectId ? (
          <>
            <ReviewPolicyForm scope="project" scopeRef={projectId} />
            {workspace ? <ReviewPolicyForm scope="workspace" scopeRef={workspace.id} /> : null}
          </>
        ) : (
          <Alert tone="info" title="No project selected" text="Select a project to edit its review policy." />
        )}
      </div>
    );
  }

  if (screen === "advanced") {
    if (activeTab === 3) {
      return <McpControlPanel />;
    }
    if (activeTab === 4 || activeTab === 5) {
      return <DiagnosticsAndSecurityPanel showRecovery />;
    }
    return (
      <div className="settings-stack">
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="agents.lease_duration_minutes"
          label="Task lease duration (minutes)"
          hint="Default 15"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="agents.lease_max_renewals"
          label="Task lease max renewals"
          hint="Default 3"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="agents.lease_sweep_seconds"
          label="Lease sweep interval (seconds)"
          hint="Default 15"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="review.lease_minutes"
          label="Review lease timeout (minutes)"
          hint="Default 30"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="hub.port"
          label="MCP server port"
          hint="Loopback port (default 0 = pick a free port)"
          kind="number"
        />
      </div>
    );
  }

  if (screen === "usage-budgets") {
    if (activeTab === 0) {
      return <UsageMetersOverview />;
    }
    if (activeTab === 2) {
      return <PriceTablePanel />;
    }
    return (
      <div className="settings-stack">
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="budgets.default_task_cost_micro_usd"
          label="Default task cost limit (micro-USD)"
          hint="Applied when a plan has no explicit budget"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="budgets.default_stage_cost_micro_usd"
          label="Default stage cost limit (micro-USD)"
          hint="Applied when a plan has no explicit budget"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="budgets.default_project_cost_micro_usd"
          label="Default project cost limit (micro-USD)"
          hint="Applied when a plan has no explicit budget"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="budgets.default_warn_threshold_pct"
          label="Default budget warn threshold %"
          hint="1 to 100"
          kind="number"
        />
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="budgets.default_over_limit_action"
          label="Default over-limit action"
          hint="pause_task, pause_project or notify"
          kind="string"
        />
        {projectId ? (
          <ProjectBudgetEditor projectId={projectId} />
        ) : (
          <Alert tone="info" title="No project selected" text="Select a project to edit its budget." />
        )}
      </div>
    );
  }

  if (screen === "tools-keys") {
    if (activeTab === 0) return <McpControlPanel />;
    if (activeTab === 1) return <AgentsPanel />;
    return <DiagnosticsAndSecurityPanel showRecovery={false} />;
  }

  if (screen === "sessions") {
    return <ActiveSessionsAndEscalationsPanel projectId={projectId} />;
  }

  if (screen === "access-security") {
    if (activeTab === 1) return <AgentsPanel />;
    return (
      <div className="settings-stack settings-stack--lg">
        <DiagnosticsAndSecurityPanel showRecovery={false} />
        <AgentsPanel />
      </div>
    );
  }

  return (
    <Alert
      tone="info"
      title="No Hub settings on this screen yet"
      text="This section has no backend settings in Phase 3, so it is disabled instead of showing placeholder values."
    />
  );
}
