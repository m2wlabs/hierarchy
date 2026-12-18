"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import Switch from "@/components/ui/Switch";
import Tag from "@/components/ui/Tag";
import type { JsonValue } from "@/lib/hub/bindings/serde_json/JsonValue";
import { hub } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { HubErrorAlert, LoadingLine, formatFinding } from "./HubStates";

const RULE_TYPES = [
  "secret_scan",
  "path_guard",
  "forbidden_pattern",
  "max_diff_size",
  "required_file_changed",
  "require_evidence_kind",
  "import_boundary",
];
const BOUNDARIES = ["before_claim", "before_complete", "before_review", "after_complete"];
const ACTIONS = ["block", "warn", "notify", "require_evidence"];
const SEVERITIES = ["info", "warning", "critical"];
const HOOK_SCOPES = ["global", "plan", "project", "stage", "phase", "task"];

type SchemaProperty = {
  type?: string;
  items?: { type?: string };
  enum?: string[];
  description?: string;
  default?: unknown;
};

function fieldsToParams(
  fields: Record<string, string>,
  properties: Record<string, SchemaProperty>,
  required: string[],
): Record<string, unknown> {
  const params: Record<string, unknown> = {};
  for (const [name, prop] of Object.entries(properties)) {
    const raw = fields[name] ?? "";
    const type = prop.type ?? "string";
    if (type === "boolean") {
      params[name] = raw === "true";
    } else if (type === "integer" || type === "number") {
      if (raw.trim() === "") {
        if (required.includes(name)) params[name] = 0;
      } else params[name] = Number(raw);
    } else if (type === "array") {
      const list = raw.split(",").map((item) => item.trim()).filter(Boolean);
      if (list.length > 0 || required.includes(name)) params[name] = list;
    } else if (raw !== "" || required.includes(name)) {
      params[name] = raw;
    }
  }
  return params;
}

function HookParamsFields({
  ruleType,
  fields,
  onChange,
}: {
  ruleType: string;
  fields: Record<string, string>;
  onChange: (next: Record<string, string>) => void;
}) {
  const { available } = useHub();
  const schemaQuery = useHubQuery(`hookSchema:${ruleType}`, () => hub.hookRuleSchema(ruleType), { enabled: available && ruleType.length > 0 });
  const schema = schemaQuery.data as { properties?: Record<string, SchemaProperty>; required?: string[] } | undefined;
  const properties = schema?.properties ?? {};
  const required = schema?.required ?? [];

  if (schemaQuery.error) return <HubErrorAlert error={schemaQuery.error} onRetry={schemaQuery.refresh} />;
  if (!schema) return <LoadingLine label="Loading rule schema…" />;
  if (Object.keys(properties).length === 0) return <p className="s-row__desc">This rule type has no parameters.</p>;

  return (
    <div className="settings-stack settings-stack--sm">
      {Object.entries(properties).map(([name, prop]) => {
        const label = `${name}${required.includes(name) ? " *" : ""}`;
        const hint = prop.description ?? `Type: ${prop.type ?? "string"}`;
        const value = fields[name] ?? (prop.type === "boolean" ? "false" : "");
        if (prop.type === "boolean") {
          return (
            <div key={name} className="settings-inline">
              <Switch aria-label={label} checked={value === "true"} onChange={(checked) => onChange({ ...fields, [name]: String(checked) })} />
              <span className="s-row__title">{label}</span>
              <span className="s-row__desc">{hint}</span>
            </div>
          );
        }
        if (prop.enum && prop.enum.length > 0) {
          return <Select key={name} label={label} options={prop.enum} value={value || prop.enum[0]} onChange={(selected) => onChange({ ...fields, [name]: selected })} />;
        }
        return (
          <Input
            key={name}
            label={label}
            hint={prop.type === "array" ? `${hint} (comma separated)` : hint}
            value={value}
            onChange={(event) => onChange({ ...fields, [name]: event.target.value })}
          />
        );
      })}
    </div>
  );
}

export function HooksPanel({
  projectId,
  workspaceId,
  selectedTaskId,
}: {
  projectId: string | null;
  workspaceId: string | null;
  selectedTaskId: string | null;
}) {
  const { available } = useHub();
  const hooksQuery = useHubQuery("hooks", () => hub.hooksList(), { enabled: available });
  const [editingId, setEditingId] = useState<string | null>(null);
  const [scope, setScope] = useState("project");
  const [scopeRefOverride, setScopeRefOverride] = useState<string | null>(null);
  const [boundary, setBoundary] = useState("before_complete");
  const [ruleType, setRuleType] = useState("secret_scan");
  const [action, setAction] = useState("block");
  const [severity, setSeverity] = useState("warning");
  const [fields, setFields] = useState<Record<string, string>>({});
  const [formError, setFormError] = useState<string | null>(null);
  const [historyOverride, setHistoryOverride] = useState<string | null>(null);
  const [waiveHookId, setWaiveHookId] = useState<string | null>(null);
  const [waiveTaskOverride, setWaiveTaskOverride] = useState<string | null>(null);
  const [waiveReason, setWaiveReason] = useState("");
  const [waiveError, setWaiveError] = useState<string | null>(null);

  const defaultScopeRef = scope === "project" ? projectId ?? "" : scope === "global" ? workspaceId ?? "" : "";
  const scopeRef = scopeRefOverride ?? defaultScopeRef;
  const historyTaskId = historyOverride ?? selectedTaskId ?? "";
  const waiveTaskId = waiveTaskOverride ?? selectedTaskId ?? "";

  const schemaQuery = useHubQuery(`hookSchema:${ruleType}`, () => hub.hookRuleSchema(ruleType), { enabled: available && ruleType.length > 0 });
  const schema = schemaQuery.data as { properties?: Record<string, SchemaProperty>; required?: string[] } | undefined;
  const runsQuery = useHubQuery(`hookRuns:${historyTaskId || "none"}`, () => hub.hookRuns(historyTaskId), { enabled: available && historyTaskId.trim().length > 0 });
  const create = useHubMutation((input: Parameters<typeof hub.hookCreate>[0]) => hub.hookCreate(input));
  const update = useHubMutation((id: string, input: Parameters<typeof hub.hookCreate>[0]) => hub.hookUpdate(id, input));
  const toggle = useHubMutation((id: string, enabled: boolean) => hub.hookToggle(id, enabled));
  const waive = useHubMutation((hookId: string, request: Parameters<typeof hub.hookWaive>[1]) => hub.hookWaive(hookId, request));

  const resetForm = () => {
    setEditingId(null);
    setBoundary("before_complete");
    setRuleType("secret_scan");
    setAction("block");
    setSeverity("warning");
    setFields({});
    setFormError(null);
    setScopeRefOverride(null);
  };

  const startEdit = (hook: NonNullable<typeof hooksQuery.data>[number]) => {
    if (hook.source !== "human") return;
    setEditingId(hook.id);
    setScope(hook.scope);
    setScopeRefOverride(hook.scope_ref ?? "");
    setBoundary(hook.boundary);
    setRuleType(hook.rule_type);
    setAction(hook.action);
    setSeverity(hook.severity);
    setFormError(null);
    let parsed: Record<string, unknown> = {};
    try {
      parsed = JSON.parse(hook.params_json) as Record<string, unknown>;
    } catch {
      parsed = {};
    }
    const nextFields: Record<string, string> = {};
    for (const [name, value] of Object.entries(parsed)) {
      nextFields[name] = Array.isArray(value) ? value.join(", ") : String(value);
    }
    setFields(nextFields);
  };

  const submitForm = async () => {
    setFormError(null);
    const properties = schema?.properties ?? {};
    const required = schema?.required ?? [];
    const params = fieldsToParams(fields, properties, required) as JsonValue;
    const input = {
      scope,
      scope_ref: scope === "global" ? null : scopeRef.trim() || null,
      boundary,
      rule_type: ruleType,
      params,
      action,
      severity,
    };
    const result = editingId ? await update.run(editingId, input) : await create.run(input);
    if (result) resetForm();
  };

  const submitWaive = async () => {
    setWaiveError(null);
    if (!waiveHookId) return;
    if (!waiveReason.trim()) {
      setWaiveError("A reason is required to waive a hook.");
      return;
    }
    const result = await waive.run(waiveHookId, { taskId: waiveTaskId.trim() || undefined, reason: waiveReason.trim() });
    if (result) {
      setWaiveHookId(null);
      setWaiveReason("");
    }
  };

  const hooks = hooksQuery.data ?? [];
  const formErrorValue = create.error ?? update.error;

  return (
    <div className="settings-stack settings-stack--lg">
      <section aria-label="Hooks" className="settings-section settings-section--tight">
        <h2 className="settings-section-label">HOOKS · {hooks.length}</h2>
        {hooksQuery.loading && !hooksQuery.data ? <LoadingLine /> : null}
        {hooksQuery.error ? <HubErrorAlert error={hooksQuery.error} onRetry={hooksQuery.refresh} /> : null}
        {toggle.error ? <HubErrorAlert error={toggle.error} /> : null}
        {waive.error ? <HubErrorAlert error={waive.error} /> : null}
        {hooks.length === 0 && !hooksQuery.loading ? (
          <EmptyState icon="sparkles" title="No hooks yet" text="Create a human hook below, or import a plan with hooks." />
        ) : (
          hooks.map((hook) => (
            <div key={hook.id} className="s-row s-row--card settings-hook-row">
              <div className="s-row__copy">
                <span className="s-row__title">
                  {hook.rule_type} · {hook.boundary} · {hook.action} ({hook.severity}){" "}
                  {hook.source === "human" ? <Tag tone="neutral">human</Tag> : <Tag tone="sun">{hook.source} · read-only</Tag>}
                  {!hook.enabled ? <Tag tone="danger">disabled</Tag> : null}
                </span>
                <span className="s-row__desc">
                  scope {hook.scope}{hook.scope_ref ? ` ${hook.scope_ref}` : ""} · v{hook.version} · params {hook.params_json}
                </span>
              </div>
              <div className="settings-actions settings-actions--wrap">
                {hook.source === "human" ? (
                  <>
                    <Button tone="ghost" size="sm" onClick={() => startEdit(hook)}>Edit</Button>
                    <Button tone="secondary" size="sm" disabled={toggle.pending} onClick={() => void toggle.run(hook.id, !hook.enabled)}>
                      {hook.enabled ? "Disable" : "Enable"}
                    </Button>
                  </>
                ) : null}
                <Button tone="ghost" size="sm" onClick={() => { setWaiveHookId(waiveHookId === hook.id ? null : hook.id); setWaiveError(null); }}>Waive</Button>
              </div>
              {waiveHookId === hook.id ? (
                <div className="settings-waiver">
                  <Input label="Waiver reason" hint="Mandatory; recorded in the audit log" value={waiveReason} onChange={(event) => setWaiveReason(event.target.value)} />
                  <Input label="Task ID" hint="Optional; empty waives by scope" value={waiveTaskId} onChange={(event) => setWaiveTaskOverride(event.target.value)} />
                  {waiveError ? <Alert tone="warning" title="Waiver needs a reason" text={waiveError} /> : null}
                  <div>
                    <Button tone="primary" size="sm" disabled={waive.pending} onClick={() => void submitWaive()}>Confirm waiver</Button>
                  </div>
                </div>
              ) : null}
            </div>
          ))
        )}
      </section>

      <section aria-label="Create or edit hook" className="settings-section">
        <h2 className="settings-section-label">{editingId ? "EDIT HUMAN HOOK" : "CREATE HUMAN HOOK"}</h2>
        <div className="settings-form-grid">
          <Select label="Scope" options={HOOK_SCOPES} value={scope} onChange={setScope} />
          <Select label="Boundary" options={BOUNDARIES} value={boundary} onChange={setBoundary} />
          <Select label="Rule type" options={RULE_TYPES} value={ruleType} onChange={(value) => { setRuleType(value); setFields({}); }} />
          <Select label="Action" options={ACTIONS} value={action} onChange={setAction} />
          <Select label="Severity" options={SEVERITIES} value={severity} onChange={setSeverity} />
        </div>
        <Input label="Scope reference ID" hint="Not used for global scope" value={scopeRef} onChange={(event) => setScopeRefOverride(event.target.value)} disabled={scope === "global"} />
        <HookParamsFields ruleType={ruleType} fields={fields} onChange={setFields} />
        {formError ? <Alert tone="warning" title="Check the hook" text={formError} /> : null}
        {formErrorValue ? <HubErrorAlert error={formErrorValue} /> : null}
        <div className="settings-actions">
          <Button tone="primary" disabled={create.pending || update.pending} onClick={() => void submitForm()}>{editingId ? "Save hook" : "Create hook"}</Button>
          {editingId ? <Button tone="ghost" onClick={resetForm}>Cancel edit</Button> : null}
        </div>
      </section>

      <section aria-label="Hook trigger history" className="settings-section">
        <h2 className="settings-section-label">TRIGGER HISTORY</h2>
        <Input label="Task ID for hook runs" hint="Select a task or paste a task ID" value={historyTaskId} onChange={(event) => setHistoryOverride(event.target.value)} />
        {runsQuery.error ? <HubErrorAlert error={runsQuery.error} onRetry={runsQuery.refresh} /> : null}
        {runsQuery.loading && historyTaskId ? <LoadingLine /> : null}
        {(runsQuery.data ?? []).length === 0 ? (
          <p className="s-row__desc">No hook runs shown for this task.</p>
        ) : (
          <ul className="settings-history-list">
            {(runsQuery.data ?? []).map((run) => (
              <li key={run.id}>
                {run.boundary} · {run.outcome} · hook {run.hook_id.slice(0, 8)}… v{run.hook_version} · {new Date(run.created_at).toLocaleString()}
                {Array.isArray(run.findings) && run.findings.length > 0 ? ` · ${run.findings.map((finding) => formatFinding(finding)).join("; ")}` : ""}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
