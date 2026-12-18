"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import AgentsPanel from "@/components/dashboard/AgentsPanel";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import ReviewPolicyForm from "@/components/settings/ReviewPolicyForm";
import type { SettingsScreenId } from "@/components/settings/settingsData";
import type { BudgetDto } from "@/lib/hub/bindings/BudgetDto";
import { hub, type SettingsScope } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

type SettingKind = "number" | "json" | "string";

function parseSettingText(text: string, kind: SettingKind): { ok: true; value: unknown } | { ok: false; error: string } {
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
    <div style={{ display: "grid", gap: 6, justifyItems: "end" }}>
      <div style={{ display: "flex", gap: 6, alignItems: "end" }}>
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
    <div className="s-row s-row--line" style={{ alignItems: "flex-start", gap: 12 }}>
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
    <div style={{ display: "grid", gap: 8 }}>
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
    <section aria-label="Project budget" style={{ display: "grid", gap: 8 }}>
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

export default function LiveSettingsPanel({ screen }: { screen: SettingsScreenId }) {
  const { available } = useHub();
  const { project, workspace } = useHubWorkspace();
  const projectId = project?.id ?? null;

  if (!available) return null;

  if (screen === "workspace") {
    return (
      <div style={{ display: "grid", gap: 12 }}>
        <h2 className="settings-section-label">PROJECT & GIT</h2>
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
          <Alert tone="info" title="No project selected" text="Create or select a project to edit project settings." />
        )}
        <SettingField
          scope="computer"
          scopeId={null}
          settingKey="git.branch_prefix"
          label="Git branch prefix"
          hint="Prefix for task branches (default hierarchy)"
          kind="string"
        />
      </div>
    );
  }

  if (screen === "safety") {
    return (
      <div style={{ display: "grid", gap: 12 }}>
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
    return (
      <div style={{ display: "grid", gap: 12 }}>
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
    return (
      <div style={{ display: "grid", gap: 12 }}>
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

  if (screen === "access-security") {
    return <AgentsPanel />;
  }

  return (
    <Alert
      tone="info"
      title="No Hub settings on this screen yet"
      text="This section has no backend settings in Phase 3, so it is disabled instead of showing placeholder values."
    />
  );
}
