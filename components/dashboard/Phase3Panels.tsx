"use client";

import { useEffect, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import Switch from "@/components/ui/Switch";
import Tag from "@/components/ui/Tag";
import ReviewPolicyForm from "@/components/settings/ReviewPolicyForm";
import type { ArtifactContentDto } from "@/lib/hub/bindings/ArtifactContentDto";
import type { JsonValue } from "@/lib/hub/bindings/serde_json/JsonValue";
import type { VerifyReportDto } from "@/lib/hub/bindings/VerifyReportDto";
import type { EscalationDto } from "@/lib/hub/bindings/EscalationDto";
import type { ReviewScope } from "@/lib/hub/client";
import { hub } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { HubErrorAlert, LoadingLine, formatFinding } from "./HubStates";

const CAP = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
function decodeBase64(base64: string): Uint8Array {
  const clean = base64.replace(/[^A-Za-z0-9+/=]/g, "");
  const pad = clean.endsWith("==") ? 2 : clean.endsWith("=") ? 1 : 0;
  const bytes = new Uint8Array((clean.length * 3) / 4 - pad);
  let buffer = 0;
  let bits = 0;
  let index = 0;
  for (const char of clean) {
    if (char === "=") break;
    const value = CAP.indexOf(char);
    if (value < 0) continue;
    buffer = (buffer << 6) | value;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes[index++] = (buffer >> bits) & 0xff;
    }
  }
  return bytes;
}

function bytesToText(bytes: Uint8Array): string {
  try {
    return new TextDecoder().decode(bytes);
  } catch {
    return Array.from(bytes, (b) => String.fromCharCode(b)).join("");
  }
}

/* ----------------------------- Review queue ----------------------------- */

export function ReviewQueuePanel({
  projectId,
  workspaceId,
  onSelectTask,
}: {
  projectId: string | null;
  workspaceId: string | null;
  onSelectTask: (id: string) => void;
}) {
  const { available } = useHub();
  const queueQuery = useHubQuery(
    `reviewQueue:${projectId ?? "all"}`,
    () => hub.reviewQueue(projectId ?? undefined),
    { enabled: available },
  );
  const requestsQuery = useHubQuery("reviewRequests:list", () => hub.reviewRequestsList(), {
    enabled: available,
  });
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available });

  const [scope, setScope] = useState<ReviewScope>("project");
  const [scopeRef, setScopeRef] = useState(projectId ?? workspaceId ?? "");
  const [targetTaskId, setTargetTaskId] = useState<string | null>(null);
  const [agentChoice, setAgentChoice] = useState("");
  const [feedback, setFeedback] = useState("");
  const [decisionNote, setDecisionNote] = useState<string | null>(null);

  const queue = queueQuery.data ?? [];
  const requests = requestsQuery.data ?? [];
  const agents = agentsQuery.data ?? [];
  const activeTaskId = targetTaskId ?? queue[0]?.id ?? null;

  const evidenceQuery = useHubQuery(
    `evidence:${activeTaskId ?? "none"}`,
    () => hub.evidenceList(activeTaskId ?? ""),
    { enabled: available && activeTaskId !== null },
  );
  const pin = useHubMutation((taskId: string, agentId: string | undefined) =>
    hub.reviewPin(taskId, agentId),
  );
  const reassign = useHubMutation((taskId: string, agentId: string | undefined) =>
    hub.reviewReassign(taskId, agentId),
  );
  const decide = useHubMutation(
    (
      taskId: string,
      approved: boolean,
      inspected: { id: string; checksum_sha256: string }[],
    ) => hub.reviewHumanDecide(taskId, approved, feedback.trim() || null, inspected),
  );

  const evidence = evidenceQuery.data ?? [];
  const inspected = evidence.map((item) => ({
    id: item.id,
    checksum_sha256: item.checksum_sha256,
  }));
  const agentOptions = ["", ...agents.map((agent) => agent.id)];
  const agentLabel = (id: string) => {
    if (!id) return "Choose agent";
    const found = agents.find((agent) => agent.id === id);
    return found ? `${found.name} (${found.tier})` : id;
  };

  const submitDecision = async (approved: boolean) => {
    if (!activeTaskId) return;
    setDecisionNote(null);
    const result = await decide.run(activeTaskId, approved, inspected);
    if (result) setDecisionNote(`Decision recorded for "${result.title}".`);
  };

  return (
    <div style={{ display: "grid", gap: 18 }}>
      <section aria-label="Review queue" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">REVIEW QUEUE · {queue.length}</h2>
        {queueQuery.loading && !queueQuery.data ? <LoadingLine /> : null}
        {queueQuery.error ? <HubErrorAlert error={queueQuery.error} onRetry={queueQuery.refresh} /> : null}
        {requestsQuery.error ? <HubErrorAlert error={requestsQuery.error} onRetry={requestsQuery.refresh} /> : null}
        {queue.length === 0 && !queueQuery.loading ? (
          <EmptyState icon="scale" title="Review queue is empty" text="Tasks appear here after they pass validation and request review." />
        ) : (
          queue.map((task) => {
            const request = requests.find((item) => item.task_id === task.id);
            return (
              <div key={task.id} className={`s-row s-row--card${activeTaskId === task.id ? " is-selected" : ""}`}>
                <div className="s-row__copy">
                  <span className="s-row__title">{task.title}</span>
                  <span className="s-row__desc">
                    min tier {task.min_tier} · required: {task.required_capabilities.join(", ") || "none"} ·
                    state {task.state}
                  </span>
                  <span className="s-row__desc">
                    claim: {request ? `${request.status}${request.claimed_by ? ` by ${request.claimed_by}` : ""}` : "no active request"}
                  </span>
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <Button tone="secondary" size="sm" onClick={() => setTargetTaskId(task.id)}>
                    {activeTaskId === task.id ? "Selected" : "Select"}
                  </Button>
                  <Button tone="ghost" size="sm" onClick={() => onSelectTask(task.id)}>
                    Open task
                  </Button>
                </div>
              </div>
            );
          })
        )}
      </section>

      {activeTaskId ? (
        <section aria-label="Reviewer assignment" style={{ display: "grid", gap: 8 }}>
          <h2 className="settings-section-label">ASSIGNMENT</h2>
          <p className="s-row__desc">
            Active task: {queue.find((task) => task.id === activeTaskId)?.title ?? activeTaskId}
          </p>
          <Select
            label="Agent"
            options={agentOptions}
            value={agentChoice}
            onChange={setAgentChoice}
          />
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button tone="secondary" size="sm" disabled={!agentChoice || pin.pending} onClick={() => void pin.run(activeTaskId, agentChoice).then(() => reassign.reset())}>
              Pin reviewer
            </Button>
            <Button tone="secondary" size="sm" disabled={reassign.pending} onClick={() => void reassign.run(activeTaskId, agentChoice || undefined)}>
              Reassign review
            </Button>
            {agentChoice ? (
              <span className="s-row__desc" style={{ alignSelf: "center" }}>
                Target: {agentLabel(agentChoice)}
              </span>
            ) : null}
          </div>
          {pin.error ? <HubErrorAlert error={pin.error} /> : null}
          {reassign.error ? <HubErrorAlert error={reassign.error} /> : null}

          <h3 className="settings-section-label">HUMAN DECISION</h3>
          {evidenceQuery.error ? <HubErrorAlert error={evidenceQuery.error} onRetry={evidenceQuery.refresh} /> : null}
          <div className="s-row s-row--card">
            <div className="s-row__copy">
              <span className="s-row__title">Inspected evidence · {inspected.length}</span>
              {inspected.length === 0 ? (
                <span className="s-row__desc">No evidence is available to inspect for this task.</span>
              ) : (
                inspected.map((item) => (
                  <span key={item.id} className="s-row__desc" style={{ wordBreak: "break-all" }}>
                    {item.id} · sha256 {item.checksum_sha256}
                  </span>
                ))
              )}
            </div>
          </div>
          <Input
            label="Decision feedback"
            hint="Optional; stored with the transition"
            value={feedback}
            onChange={(event) => setFeedback(event.target.value)}
          />
          {decide.error ? <HubErrorAlert error={decide.error} /> : null}
          {decisionNote ? <Alert tone="success" title="Review decided" text={decisionNote} /> : null}
          <div style={{ display: "flex", gap: 8 }}>
            <Button tone="primary" size="sm" disabled={decide.pending} onClick={() => void submitDecision(true)}>
              Approve
            </Button>
            <Button tone="danger" size="sm" disabled={decide.pending} onClick={() => void submitDecision(false)}>
              Reject
            </Button>
          </div>
        </section>
      ) : null}

      <section aria-label="Review policy editor" style={{ display: "grid", gap: 8 }}>
        <h2 className="settings-section-label">REVIEW POLICY EDITOR</h2>
        <Select
          label="Policy scope"
          options={["workspace", "project", "stage", "phase", "task"]}
          value={scope}
          onChange={(value) => setScope(value as ReviewScope)}
        />
        <Input
          label="Scope reference ID"
          hint="Workspace, project, stage, phase or task ID"
          value={scopeRef}
          onChange={(event) => setScopeRef(event.target.value)}
        />
        <ReviewPolicyForm scope={scope} scopeRef={scopeRef.trim()} />
      </section>
    </div>
  );
}

/* --------------------------------- Hooks -------------------------------- */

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
  const schemaQuery = useHubQuery(
    `hookSchema:${ruleType}`,
    () => hub.hookRuleSchema(ruleType),
    { enabled: available && ruleType.length > 0 },
  );
  const schema = schemaQuery.data as
    | { properties?: Record<string, SchemaProperty>; required?: string[] }
    | undefined;
  const properties = schema?.properties ?? {};
  const required = schema?.required ?? [];

  if (schemaQuery.error) return <HubErrorAlert error={schemaQuery.error} onRetry={schemaQuery.refresh} />;
  if (!schema) return <LoadingLine label="Loading rule schema…" />;
  if (Object.keys(properties).length === 0) {
    return <p className="s-row__desc">This rule type has no parameters.</p>;
  }

  return (
    <div style={{ display: "grid", gap: 8 }}>
      {Object.entries(properties).map(([name, prop]) => {
        const label = `${name}${required.includes(name) ? " *" : ""}`;
        const hint = prop.description ?? `Type: ${prop.type ?? "string"}`;
        const value = fields[name] ?? (prop.type === "boolean" ? "false" : "");
        if (prop.type === "boolean") {
          return (
            <div key={name} style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Switch
                aria-label={label}
                checked={value === "true"}
                onChange={(checked) => onChange({ ...fields, [name]: String(checked) })}
              />
              <span className="s-row__title">{label}</span>
              <span className="s-row__desc">{hint}</span>
            </div>
          );
        }
        if (prop.enum && prop.enum.length > 0) {
          return (
            <Select
              key={name}
              label={label}
              options={prop.enum}
              value={value || prop.enum[0]}
              onChange={(selected) => onChange({ ...fields, [name]: selected })}
            />
          );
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

  const defaultScopeRef =
    scope === "project" ? projectId ?? "" : scope === "global" ? workspaceId ?? "" : "";
  const scopeRef = scopeRefOverride ?? defaultScopeRef;
  const historyTaskId = historyOverride ?? selectedTaskId ?? "";
  const waiveTaskId = waiveTaskOverride ?? selectedTaskId ?? "";

  const schemaQuery = useHubQuery(
    `hookSchema:${ruleType}`,
    () => hub.hookRuleSchema(ruleType),
    { enabled: available && ruleType.length > 0 },
  );
  const schema = schemaQuery.data as { properties?: Record<string, SchemaProperty>; required?: string[] } | undefined;

  const runsQuery = useHubQuery(
    `hookRuns:${historyTaskId || "none"}`,
    () => hub.hookRuns(historyTaskId),
    { enabled: available && historyTaskId.trim().length > 0 },
  );

  const create = useHubMutation((input: Parameters<typeof hub.hookCreate>[0]) => hub.hookCreate(input));
  const update = useHubMutation((id: string, input: Parameters<typeof hub.hookCreate>[0]) =>
    hub.hookUpdate(id, input),
  );
  const toggle = useHubMutation((id: string, enabled: boolean) => hub.hookToggle(id, enabled));
  const waive = useHubMutation((hookId: string, request: Parameters<typeof hub.hookWaive>[1]) =>
    hub.hookWaive(hookId, request),
  );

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
    const result = editingId
      ? await update.run(editingId, input)
      : await create.run(input);
    if (result) resetForm();
  };

  const submitWaive = async () => {
    setWaiveError(null);
    if (!waiveHookId) return;
    if (!waiveReason.trim()) {
      setWaiveError("A reason is required to waive a hook.");
      return;
    }
    const result = await waive.run(waiveHookId, {
      taskId: waiveTaskId.trim() || undefined,
      reason: waiveReason.trim(),
    });
    if (result) {
      setWaiveHookId(null);
      setWaiveReason("");
    }
  };

  const hooks = hooksQuery.data ?? [];
  const formErrorValue = create.error ?? update.error;

  return (
    <div style={{ display: "grid", gap: 18 }}>
      <section aria-label="Hooks" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">HOOKS · {hooks.length}</h2>
        {hooksQuery.loading && !hooksQuery.data ? <LoadingLine /> : null}
        {hooksQuery.error ? <HubErrorAlert error={hooksQuery.error} onRetry={hooksQuery.refresh} /> : null}
        {toggle.error ? <HubErrorAlert error={toggle.error} /> : null}
        {waive.error ? <HubErrorAlert error={waive.error} /> : null}
        {hooks.length === 0 && !hooksQuery.loading ? (
          <EmptyState icon="sparkles" title="No hooks yet" text="Create a human hook below, or import a plan with hooks." />
        ) : (
          hooks.map((hook) => (
            <div key={hook.id} className="s-row s-row--card">
              <div className="s-row__copy">
                <span className="s-row__title">
                  {hook.rule_type} · {hook.boundary} · {hook.action} ({hook.severity}){" "}
                  {hook.source === "human" ? (
                    <Tag tone="neutral">human</Tag>
                  ) : (
                    <Tag tone="sun">{hook.source} · read-only</Tag>
                  )}
                  {!hook.enabled ? <Tag tone="danger">disabled</Tag> : null}
                </span>
                <span className="s-row__desc">
                  scope {hook.scope}{hook.scope_ref ? ` ${hook.scope_ref}` : ""} · v{hook.version} · params {hook.params_json}
                </span>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {hook.source === "human" ? (
                  <>
                    <Button tone="ghost" size="sm" onClick={() => startEdit(hook)}>
                      Edit
                    </Button>
                    <Button
                      tone="secondary"
                      size="sm"
                      disabled={toggle.pending}
                      onClick={() => void toggle.run(hook.id, !hook.enabled)}
                    >
                      {hook.enabled ? "Disable" : "Enable"}
                    </Button>
                  </>
                ) : null}
                <Button
                  tone="ghost"
                  size="sm"
                  onClick={() => {
                    setWaiveHookId(waiveHookId === hook.id ? null : hook.id);
                    setWaiveError(null);
                  }}
                >
                  Waive
                </Button>
              </div>
              {waiveHookId === hook.id ? (
                <div style={{ flexBasis: "100%", display: "grid", gap: 6, marginTop: 8 }}>
                  <Input
                    label="Waiver reason"
                    hint="Mandatory; recorded in the audit log"
                    value={waiveReason}
                    onChange={(event) => setWaiveReason(event.target.value)}
                  />
                  <Input
                    label="Task ID"
                    hint="Optional; empty waives by scope"
                    value={waiveTaskId}
                    onChange={(event) => setWaiveTaskOverride(event.target.value)}
                  />
                  {waiveError ? <Alert tone="warning" title="Waiver needs a reason" text={waiveError} /> : null}
                  <div>
                    <Button tone="primary" size="sm" disabled={waive.pending} onClick={() => void submitWaive()}>
                      Confirm waiver
                    </Button>
                  </div>
                </div>
              ) : null}
            </div>
          ))
        )}
      </section>

      <section aria-label="Create or edit hook" style={{ display: "grid", gap: 8 }}>
        <h2 className="settings-section-label">{editingId ? "EDIT HUMAN HOOK" : "CREATE HUMAN HOOK"}</h2>
        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
          <Select label="Scope" options={HOOK_SCOPES} value={scope} onChange={setScope} />
          <Select label="Boundary" options={BOUNDARIES} value={boundary} onChange={setBoundary} />
          <Select label="Rule type" options={RULE_TYPES} value={ruleType} onChange={(value) => { setRuleType(value); setFields({}); }} />
          <Select label="Action" options={ACTIONS} value={action} onChange={setAction} />
          <Select label="Severity" options={SEVERITIES} value={severity} onChange={setSeverity} />
        </div>
        <Input
          label="Scope reference ID"
          hint="Not used for global scope"
          value={scopeRef}
          onChange={(event) => setScopeRefOverride(event.target.value)}
          disabled={scope === "global"}
        />
        <HookParamsFields ruleType={ruleType} fields={fields} onChange={setFields} />
        {formError ? <Alert tone="warning" title="Check the hook" text={formError} /> : null}
        {formErrorValue ? <HubErrorAlert error={formErrorValue} /> : null}
        <div style={{ display: "flex", gap: 8 }}>
          <Button tone="primary" disabled={create.pending || update.pending} onClick={() => void submitForm()}>
            {editingId ? "Save hook" : "Create hook"}
          </Button>
          {editingId ? (
            <Button tone="ghost" onClick={resetForm}>
              Cancel edit
            </Button>
          ) : null}
        </div>
      </section>

      <section aria-label="Hook trigger history" style={{ display: "grid", gap: 8 }}>
        <h2 className="settings-section-label">TRIGGER HISTORY</h2>
        <Input
          label="Task ID for hook runs"
          hint="Select a task or paste a task ID"
          value={historyTaskId}
          onChange={(event) => setHistoryOverride(event.target.value)}
        />
        {runsQuery.error ? <HubErrorAlert error={runsQuery.error} onRetry={runsQuery.refresh} /> : null}
        {runsQuery.loading && historyTaskId ? <LoadingLine /> : null}
        {(runsQuery.data ?? []).length === 0 ? (
          <p className="s-row__desc">No hook runs shown for this task.</p>
        ) : (
          <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
            {(runsQuery.data ?? []).map((run) => (
              <li key={run.id}>
                {run.boundary} · {run.outcome} · hook {run.hook_id.slice(0, 8)}… v{run.hook_version} ·{" "}
                {new Date(run.created_at).toLocaleString()}
                {Array.isArray(run.findings) && run.findings.length > 0
                  ? ` · ${run.findings.map((finding) => formatFinding(finding)).join("; ")}`
                  : ""}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

/* ----------------------------- Evidence Vault --------------------------- */

function ShikiDiff({ text }: { text: string }) {
  const [html, setHtml] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    void Promise.all([
      import("shiki/core"),
      import("shiki/engine/javascript"),
      import("shiki/langs/diff.mjs"),
      import("shiki/themes/github-dark.mjs"),
    ])
      .then(async ([core, engine, diffLang, darkTheme]) => {
        const highlighter = await core.createHighlighterCore({
          themes: [darkTheme.default],
          langs: [diffLang.default],
          engine: engine.createJavaScriptRegexEngine(),
        });
        return highlighter.codeToHtml(text, { lang: "diff", theme: "github-dark" });
      })
      .then((rendered) => {
        if (!cancelled) setHtml(rendered);
      })
      .catch(() => {
        // Fall back to the plain <pre> diff when Shiki fails to load.
      });
    return () => {
      cancelled = true;
    };
  }, [text]);
  if (html) return <div dangerouslySetInnerHTML={{ __html: html }} />;
  return <pre style={{ fontSize: 12, overflowX: "auto" }}>{text}</pre>;
}

export function VaultPanel({
  projectId,
  selectedTaskId,
}: {
  projectId: string | null;
  selectedTaskId: string | null;
}) {
  const { available } = useHub();
  const tasksQuery = useHubQuery(
    `tasks:${projectId ?? "none"}`,
    () => hub.taskList({ projectId: projectId ?? undefined }),
    { enabled: available && projectId !== null },
  );
  const [taskOverride, setTaskOverride] = useState<string | null>(null);
  const [kindFilter, setKindFilter] = useState("all");
  const [exportPath, setExportPath] = useState("");
  const [exportedPath, setExportedPath] = useState<string | null>(null);
  const [viewed, setViewed] = useState<ArtifactContentDto | null>(null);
  const [viewError, setViewError] = useState<string | null>(null);

  const taskId =
    taskOverride ?? selectedTaskId ?? tasksQuery.data?.[0]?.id ?? "";

  const artifactsQuery = useHubQuery(
    `artifacts:${taskId || "none"}`,
    () => hub.artifactsList(taskId),
    { enabled: available && taskId.length > 0 },
  );
  const vaultQuery = useHubQuery("vault", () => hub.vaultVerify(), { enabled: available });
  const readArtifact = useHubMutation((id: string) => hub.evidenceArtifactRead(id));
  const exportArtifact = useHubMutation((id: string, path: string) =>
    hub.evidenceExport(id, path),
  );

  const artifacts = (artifactsQuery.data ?? []).filter(
    (artifact) => kindFilter === "all" || artifact.kind === kindFilter,
  );
  const kinds = ["all", ...Array.from(new Set((artifactsQuery.data ?? []).map((item) => item.kind)))];
  const vault = vaultQuery.data;

  const view = async (id: string) => {
    setViewError(null);
    const result = await readArtifact.run(id);
    if (result) setViewed(result);
    else setViewError("Could not read the artifact from the vault.");
  };

  const integrityTag = (id: string, sha: string) => {
    if (!vault) return <Tag tone="neutral">unverified</Tag>;
    if (vault.corrupt.includes(id) || vault.corrupt.includes(sha)) {
      return <Tag tone="danger">corrupt</Tag>;
    }
    if (vault.missing.includes(id) || vault.missing.includes(sha)) {
      return <Tag tone="danger">missing</Tag>;
    }
    return <Tag tone="success">checksum ok</Tag>;
  };

  return (
    <div style={{ display: "grid", gap: 18 }}>
      <section aria-label="Evidence vault" style={{ display: "grid", gap: 10 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <h2 className="settings-section-label" style={{ margin: 0 }}>EVIDENCE VAULT</h2>
          <span style={{ flex: 1 }} />
          <Button tone="secondary" size="sm" disabled={vaultQuery.loading} onClick={() => vaultQuery.refresh()}>
            {vaultQuery.loading ? "Verifying…" : "Verify vault"}
          </Button>
        </div>
        {vaultQuery.error ? <HubErrorAlert error={vaultQuery.error} onRetry={vaultQuery.refresh} /> : null}
        {vault ? (
          <Alert
            tone={vault.ok ? "success" : "danger"}
            title={vault.ok ? "Vault integrity OK" : "Vault integrity failed"}
            text={`Checked ${vault.checked} artifacts. Missing: ${vault.missing.length}. Corrupt: ${vault.corrupt.length}.`}
          />
        ) : null}
        <Select
          label="Task"
          options={["", ...(tasksQuery.data ?? []).map((task) => task.id)]}
          value={taskId}
          onChange={setTaskOverride}
        />
        {tasksQuery.loading ? <LoadingLine label="Loading tasks…" /> : null}
        <Select label="Kind filter" options={kinds} value={kindFilter} onChange={setKindFilter} />
        {artifactsQuery.loading && !artifactsQuery.data ? <LoadingLine /> : null}
        {artifactsQuery.error ? <HubErrorAlert error={artifactsQuery.error} onRetry={artifactsQuery.refresh} /> : null}
        {artifacts.length === 0 && !artifactsQuery.loading ? (
          <EmptyState icon="shield-check" title="No artifacts" text="Post evidence with an artifact (screenshot, log, test output or diff) to fill the vault." />
        ) : (
          artifacts.map((artifact) => (
            <div key={artifact.id} className="s-row s-row--card">
              <div className="s-row__copy">
                <span className="s-row__title">
                  {artifact.kind} · {artifact.filename ?? artifact.mime} {integrityTag(artifact.id, artifact.sha256)}
                </span>
                <span className="s-row__desc" style={{ wordBreak: "break-all" }}>
                  {artifact.id} · {artifact.size_bytes} bytes · sha256 {artifact.sha256}
                </span>
              </div>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center" }}>
                <Button tone="secondary" size="sm" onClick={() => void view(artifact.id)}>
                  View
                </Button>
                <Input
                  label="Export path"
                  hint=""
                  placeholder="/tmp/exported-artifact"
                  value={exportPath}
                  onChange={(event) => setExportPath(event.target.value)}
                />
                <Button
                  tone="ghost"
                  size="sm"
                  disabled={exportArtifact.pending || !exportPath.trim()}
                  onClick={() => {
                    void exportArtifact.run(artifact.id, exportPath.trim()).then((result) => {
                      if (result) setExportedPath(result);
                    });
                  }}
                >
                  Export
                </Button>
              </div>
            </div>
          ))
        )}
        {exportArtifact.error ? <HubErrorAlert error={exportArtifact.error} /> : null}
        {exportedPath ? <Alert tone="success" title="Artifact exported" text={exportedPath} /> : null}
      </section>

      {viewed ? (
        <section aria-label="Artifact viewer" style={{ display: "grid", gap: 8 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <h2 className="settings-section-label" style={{ margin: 0 }}>
              VIEWER · {viewed.artifact.kind}
            </h2>
            <span style={{ flex: 1 }} />
            <Button tone="ghost" size="sm" onClick={() => setViewed(null)}>
              Close viewer
            </Button>
          </div>
          <p className="s-row__desc" style={{ wordBreak: "break-all" }}>
            checksum sha256 {viewed.artifact.sha256} {integrityTag(viewed.artifact.id, viewed.artifact.sha256)}
          </p>
          {viewed.artifact.kind.includes("screenshot") || viewed.artifact.mime.startsWith("image/") ? (
            // eslint-disable-next-line @next/next/no-img-element
            <img
              src={`data:${viewed.artifact.mime};base64,${viewed.data_base64}`}
              alt={`Screenshot artifact ${viewed.artifact.filename ?? viewed.artifact.id}`}
              style={{ maxWidth: "100%", border: "1px solid var(--border, #333)" }}
            />
          ) : viewed.artifact.kind.includes("diff") ? (
            <ShikiDiff
              key={viewed.artifact.id}
              text={bytesToText(decodeBase64(viewed.data_base64))}
            />
          ) : (
            <pre style={{ fontSize: 12, overflowX: "auto", whiteSpace: "pre-wrap" }}>
              {bytesToText(decodeBase64(viewed.data_base64))}
            </pre>
          )}
        </section>
      ) : null}
      {viewError ? <Alert tone="danger" title="Artifact read failed" text={viewError} /> : null}
    </div>
  );
}

/* ------------------------------ Escalations ----------------------------- */

const ESCALATION_ACTIONS = [
  "send_back_with_guidance",
  "reassign",
  "request_human",
  "amend_feedback",
  "cancel_hold",
  "reset_counter",
];

export function EscalationsPanel() {
  const { available } = useHub();
  const query = useHubQuery("escalations", () => hub.escalationList(), { enabled: available });
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [action, setAction] = useState("send_back_with_guidance");
  const [guidance, setGuidance] = useState("");
  const [error, setError] = useState<string | null>(null);

  const escalations: EscalationDto[] = query.data ?? [];
  const active = escalations.find((item) => item.id === selectedId) ?? null;
  const historyQuery = useHubQuery(
    `history:${active?.task_id ?? "none"}`,
    () => hub.taskHistory(active?.task_id ?? ""),
    { enabled: available && active !== null },
  );
  const guidanceQuery = useHubQuery(
    `taskGuidance:${active?.task_id ?? "none"}`,
    () => hub.taskGuidance(active?.task_id ?? ""),
    { enabled: available && active !== null },
  );
  const resolve = useHubMutation(
    (id: string, chosen: Parameters<typeof hub.escalationResolve>[1], note?: string) =>
      hub.escalationResolve(id, chosen, note),
  );

  const submit = async () => {
    setError(null);
    if (!active) return;
    if (action === "send_back_with_guidance" && !guidance.trim()) {
      setError("Guidance text is required when sending a task back.");
      return;
    }
    const result = await resolve.run(
      active.id,
      action as Parameters<typeof hub.escalationResolve>[1],
      guidance.trim() || undefined,
    );
    if (result) setGuidance("");
  };

  return (
    <div style={{ display: "grid", gap: 18 }}>
      <section aria-label="Escalation inbox" style={{ display: "grid", gap: 10 }}>
        <h2 className="settings-section-label">
          ESCALATIONS · {escalations.filter((item) => item.status === "open").length} open
        </h2>
        {query.loading && !query.data ? <LoadingLine /> : null}
        {query.error ? <HubErrorAlert error={query.error} onRetry={query.refresh} /> : null}
        {escalations.length === 0 && !query.loading ? (
          <EmptyState icon="alert-triangle" title="No escalations" text="Escalations appear when a task needs a leader or human decision." />
        ) : (
          escalations.map((item) => (
            <div key={item.id} className="s-row s-row--card">
              <div className="s-row__copy">
                <span className="s-row__title">
                  Task {item.task_id.slice(0, 8)} · level {item.level} · {item.status}
                </span>
                <span className="s-row__desc">
                  reason {item.reason ?? "—"} · leader {item.leader_agent_id ?? "—"} · deadline{" "}
                  {item.deadline_at ? new Date(item.deadline_at).toLocaleString() : "—"}
                  {item.resolution ? ` · resolution ${item.resolution}` : ""}
                </span>
              </div>
              <Button tone="secondary" size="sm" onClick={() => setSelectedId(item.id)}>
                {selectedId === item.id ? "Selected" : "Inspect"}
              </Button>
            </div>
          ))
        )}
      </section>

      {active ? (
        <section aria-label="Escalation actions" style={{ display: "grid", gap: 8 }}>
          <h2 className="settings-section-label">GUIDANCE & HUMAN ACTIONS</h2>
          <Select label="Action" options={ESCALATION_ACTIONS} value={action} onChange={setAction} />
          <Input
            label="Guidance"
            hint="Required for send_back_with_guidance; stored as task guidance"
            value={guidance}
            onChange={(event) => setGuidance(event.target.value)}
          />
          {error ? <Alert tone="warning" title="Guidance needed" text={error} /> : null}
          {resolve.error ? <HubErrorAlert error={resolve.error} /> : null}
          <div>
            <Button tone="primary" size="sm" disabled={resolve.pending || active.status !== "open"} onClick={() => void submit()}>
              Apply action
            </Button>
          </div>
          <h3 className="settings-section-label">TASK HISTORY</h3>
          <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
            {(historyQuery.data ?? []).map((item) => (
              <li key={item.id}>
                {item.from_state} → {item.to_state} ({item.event}) · {item.actor_type}
                {item.reason ? ` · ${item.reason}` : ""}
              </li>
            ))}
          </ul>
          <h3 className="settings-section-label">GUIDANCE HISTORY</h3>
          {(guidanceQuery.data ?? []).length === 0 ? (
            <p className="s-row__desc">No guidance recorded for this task.</p>
          ) : (
            <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}>
              {(guidanceQuery.data ?? []).map((item, index) => {
                const record = item as Record<string, unknown>;
                return (
                  <li key={index}>
                    {String(record.text ?? record.note ?? record.guidance ?? JSON.stringify(item))}
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      ) : null}
    </div>
  );
}

/* ------------------------------- Audit Log ------------------------------ */

export function AuditPanel({ projectId }: { projectId: string | null }) {
  const { available } = useHub();
  const [draftAction, setDraftAction] = useState("");
  const [draftEntityType, setDraftEntityType] = useState("");
  const [draftActorType, setDraftActorType] = useState("");
  const [draftProjectId, setDraftProjectId] = useState(projectId ?? "");
  const [applied, setApplied] = useState({
    action: "",
    entity_type: "",
    actor_type: "",
    project_id: projectId ?? "",
  });
  const [offset, setOffset] = useState(0);
  const limit = 50;

  const filter = {
    action: applied.action.trim() || null,
    entity_type: applied.entity_type.trim() || null,
    actor_type: applied.actor_type.trim() || null,
    project_id: applied.project_id.trim() || null,
  };
  const auditQuery = useHubQuery(
    `audit:${JSON.stringify(filter)}:${offset}`,
    () => hub.auditList(filter, limit, offset),
    { enabled: available },
  );
  const verify = useHubMutation(() => hub.auditVerify());
  const [verifyReport, setVerifyReport] = useState<VerifyReportDto | null>(null);

  const page = auditQuery.data;
  const total = page?.total ?? 0;

  return (
    <div style={{ display: "grid", gap: 14 }}>
      <section aria-label="Audit filters" style={{ display: "grid", gap: 8 }}>
        <h2 className="settings-section-label">AUDIT LOG · {total}</h2>
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(160px, 1fr))", gap: 8 }}>
          <Input label="Action" hint="" placeholder="task.transition" value={draftAction} onChange={(event) => setDraftAction(event.target.value)} />
          <Input label="Entity type" hint="" placeholder="task" value={draftEntityType} onChange={(event) => setDraftEntityType(event.target.value)} />
          <Input label="Actor type" hint="" placeholder="human" value={draftActorType} onChange={(event) => setDraftActorType(event.target.value)} />
          <Input label="Project ID" hint="" placeholder="project id" value={draftProjectId} onChange={(event) => setDraftProjectId(event.target.value)} />
        </div>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <Button
            tone="secondary"
            size="sm"
            onClick={() => {
              setOffset(0);
              setApplied({
                action: draftAction,
                entity_type: draftEntityType,
                actor_type: draftActorType,
                project_id: draftProjectId,
              });
            }}
          >
            Apply filters
          </Button>
          <Button
            tone="primary"
            size="sm"
            disabled={verify.pending}
            onClick={() => {
              void verify.run().then((result) => {
                if (result) setVerifyReport(result);
              });
            }}
          >
            {verify.pending ? "Verifying…" : "Verify chain"}
          </Button>
        </div>
        {verify.error ? <HubErrorAlert error={verify.error} /> : null}
        {verifyReport ? (
          <Alert
            tone={verifyReport.ok ? "success" : "danger"}
            title={verifyReport.ok ? "Audit chain verified" : "Audit chain broken"}
            text={`Checked ${verifyReport.checked} records.${verifyReport.first_bad_seq !== null ? ` First bad seq: ${verifyReport.first_bad_seq}.` : ""}`}
          />
        ) : null}
        {auditQuery.error ? <HubErrorAlert error={auditQuery.error} onRetry={auditQuery.refresh} /> : null}
        {auditQuery.loading && !page ? <LoadingLine /> : null}
        {page && page.records.length === 0 ? (
          <EmptyState icon="history" title="No audit records" text="Adjust the filters or run an action in the Hub." />
        ) : (
          <ul style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: 6 }}>
            {(page?.records ?? []).map((record) => (
              <li key={record.id} className="s-row s-row--line">
                <div className="s-row__copy">
                  <span className="s-row__title">
                    #{record.seq} · {record.action} · {record.actor_type}
                    {record.actor_id ? ` ${record.actor_id}` : ""}
                  </span>
                  <span className="s-row__desc">
                    {record.entity_type} {record.entity_id ?? "—"} · {new Date(record.ts).toLocaleString()} · hash{" "}
                    {record.hash.slice(0, 16)}…
                  </span>
                  <span className="s-row__desc" style={{ wordBreak: "break-all" }}>
                    {JSON.stringify(record.payload)}
                  </span>
                </div>
              </li>
            ))}
          </ul>
        )}
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <Button tone="secondary" size="sm" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - limit))}>
            Previous
          </Button>
          <span className="s-row__desc">
            {total === 0 ? "0" : `${offset + 1}–${Math.min(offset + limit, total)}`} of {total}
          </span>
          <Button tone="secondary" size="sm" disabled={offset + limit >= total} onClick={() => setOffset(offset + limit)}>
            Next
          </Button>
        </div>
      </section>
    </div>
  );
}
