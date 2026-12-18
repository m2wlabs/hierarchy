"use client";

import { useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Select from "@/components/ui/Select";
import Switch from "@/components/ui/Switch";
import Tag from "@/components/ui/Tag";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import type { ProviderSummaryDto } from "@/lib/hub/bindings/ProviderSummaryDto";
import type { TierRouteDto } from "@/lib/hub/bindings/TierRouteDto";
import type { TierRouteEntryDto } from "@/lib/hub/bindings/TierRouteEntryDto";
import { hub, type ProviderTierRole, type RouteScope } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";

const ROLE_META: Record<ProviderTierRole, { label: string; hint: string }> = {
  leader: {
    label: "Leader",
    hint: "Frontier reasoning, planning and delegation.",
  },
  reviewer: {
    label: "Reviewer",
    hint: "Independent verifier. Pin a different provider family for true cross-family review.",
  },
  specialist: {
    label: "Specialist",
    hint: "Domain expert for deep debugging, security audits and browser testing.",
  },
  worker: {
    label: "Worker",
    hint: "High-volume coder. Prompt caching keeps repeated context cheap.",
  },
  browser_subagent: {
    label: "Browser subagent",
    hint: "Auxiliary vision model that reads screenshots from the in-app browser.",
  },
  memory_extractor: {
    label: "Memory extractor",
    hint: "Compact JSON helper that proposes durable memory lessons.",
  },
};

const EFFORTS = ["none", "minimal", "low", "medium", "high", "max"];

function roleRows(routes: TierRouteDto[], role: ProviderTierRole): TierRouteDto[] {
  return routes
    .filter((row) => row.role === role)
    .sort((a, b) => a.priority - b.priority);
}

function toEntries(rows: TierRouteDto[]): TierRouteEntryDto[] {
  return rows.map((row) => ({
    provider_id: row.provider_id,
    model_id: row.model_id,
    reasoning_effort: row.reasoning_effort,
    context_override: row.context_override,
    allow_cross_provider: row.allow_cross_provider,
  }));
}

function modelIdsFor(provider: ProviderSummaryDto | undefined, current: string): string[] {
  const ids = (provider?.models ?? []).map((model) => model.model_id);
  if (current && !ids.includes(current)) ids.push(current);
  if (ids.length === 0) return [""];
  return ids;
}

function firstModelId(provider: ProviderSummaryDto | undefined): string {
  return provider?.models[0]?.model_id ?? "";
}

function RoleChainForm({
  role,
  initialChain,
  scope,
  scopeRef,
  providers,
  maxEntries,
  showTuning,
  showCrossProvider,
  onSaved,
}: {
  role: ProviderTierRole;
  initialChain: TierRouteEntryDto[];
  scope: RouteScope;
  scopeRef: string;
  providers: ProviderSummaryDto[];
  maxEntries: number;
  showTuning: boolean;
  showCrossProvider: boolean;
  onSaved: (message: string) => void;
}) {
  const save = useHubMutation((chain: TierRouteEntryDto[]) =>
    hub.tierRouteSet(scope, scopeRef, role, chain),
  );
  const [chain, setChain] = useState<TierRouteEntryDto[]>(
    initialChain.length > 0
      ? initialChain
      : [
          {
            provider_id: providers[0]?.id ?? "",
            model_id: firstModelId(providers[0]),
            reasoning_effort: null,
            context_override: null,
            allow_cross_provider: true,
          },
        ],
  );
  const [localError, setLocalError] = useState<string | null>(null);
  const meta = ROLE_META[role];

  const providerOptions = (currentId: string) => {
    const options = providers.map((provider) => provider.display_name);
    const currentName = providers.find((provider) => provider.id === currentId)?.display_name;
    if (currentId && !currentName) options.push(currentId);
    if (options.length === 0) options.push("");
    return options;
  };

  const providerIdOf = (displayName: string) =>
    providers.find((provider) => provider.display_name === displayName)?.id ?? displayName;

  const updateEntry = (index: number, patch: Partial<TierRouteEntryDto>) => {
    setChain((prev) => prev.map((entry, i) => (i === index ? { ...entry, ...patch } : entry)));
  };

  const submit = async () => {
    setLocalError(null);
    if (chain.length === 0) {
      setLocalError("Add at least one provider and model.");
      return;
    }
    if (chain.some((entry) => !entry.provider_id.trim() || !entry.model_id.trim())) {
      setLocalError("Every route entry needs a provider and a model.");
      return;
    }
    if (chain.some((entry) => entry.context_override !== null && entry.context_override <= 0)) {
      setLocalError("Context window override must be a positive token count.");
      return;
    }
    const result = await save.run(chain);
    if (result) onSaved(`${meta.label} route saved (${result.length} entry).`);
  };

  return (
    <section aria-label={`${meta.label} route`} className="settings-section">
      <h3 className="settings-section-label">{meta.label.toUpperCase()}</h3>
      <p className="s-row__desc">{meta.hint}</p>
      {save.error ? <HubErrorAlert error={save.error} /> : null}
      {localError ? <Alert tone="warning" title="Check the route" text={localError} /> : null}
      <ul className="settings-list">
        {chain.map((entry, index) => {
          const provider = providers.find((item) => item.id === entry.provider_id);
          const models = modelIdsFor(provider, entry.model_id);
          const providerLabel = provider?.display_name ?? entry.provider_id;
          return (
            <li key={index} className="s-row s-row--card">
              <div className="s-row__copy">
                <span className="s-row__title">
                  <Tag tone={index === 0 ? "sun" : "neutral"}>
                    {index === 0 ? "Primary" : `Fallback ${index}`}
                  </Tag>{" "}
                  {entry.provider_id || "Select a provider"}
                </span>
                <span className="s-row__desc">
                  {entry.model_id || "Select a model"}
                  {entry.reasoning_effort ? ` · effort ${entry.reasoning_effort}` : ""}
                </span>
              </div>
              <div className="settings-provider-controls">
                <div className="settings-form-grid">
                  <Select
                    label="Provider"
                    options={providerOptions(entry.provider_id)}
                    value={providerLabel}
                    onChange={(value) => {
                      const nextId = providerIdOf(value);
                      const nextProvider = providers.find((item) => item.id === nextId);
                      const nextModels = nextProvider?.models ?? [];
                      const keepModel =
                        entry.model_id && nextModels.some((model) => model.model_id === entry.model_id)
                          ? entry.model_id
                          : firstModelId(nextProvider);
                      updateEntry(index, { provider_id: nextId, model_id: keepModel });
                    }}
                  />
                  {models.length > 1 || (provider?.models.length ?? 0) > 0 ? (
                    <Select
                      label="Model"
                      options={models}
                      value={entry.model_id || models[0]}
                      onChange={(value) => updateEntry(index, { model_id: value })}
                    />
                  ) : (
                    <Input
                      label="Model id"
                      placeholder="e.g. claude-sonnet-4"
                      value={entry.model_id}
                      onChange={(event) => updateEntry(index, { model_id: event.target.value })}
                    />
                  )}
                  {showTuning ? (
                    <Select
                      label="Reasoning effort"
                      options={EFFORTS}
                      value={entry.reasoning_effort ?? "none"}
                      onChange={(value) =>
                        updateEntry(index, { reasoning_effort: value === "none" ? null : value })
                      }
                    />
                  ) : null}
                  {showTuning ? (
                    <Input
                      label="Context window override"
                      hint="Leave empty to use the model default"
                      placeholder="0"
                      value={entry.context_override === null ? "" : String(entry.context_override)}
                      onChange={(event) => {
                        const raw = event.target.value.trim();
                        updateEntry(index, {
                          context_override: raw === "" ? null : Number(raw),
                        });
                      }}
                    />
                  ) : null}
                  {showCrossProvider ? (
                    <div className="settings-inline">
                      <Switch
                        aria-label={`Allow cross-provider fallback at position ${index}`}
                        checked={entry.allow_cross_provider ?? true}
                        onChange={(checked) =>
                          updateEntry(index, { allow_cross_provider: checked })
                        }
                      />
                      <span className="s-row__desc">Allow cross-provider fallback</span>
                    </div>
                  ) : null}
                </div>
                <div className="settings-actions">
                  <Button
                    tone="ghost"
                    size="sm"
                    disabled={chain.length <= 1}
                    onClick={() => setChain((prev) => prev.filter((_, i) => i !== index))}
                  >
                    Remove
                  </Button>
                </div>
              </div>
            </li>
          );
        })}
      </ul>
      <div className="settings-actions">
        {maxEntries > 1 ? (
          <Button
            tone="secondary"
            size="sm"
            disabled={chain.length >= maxEntries || providers.length === 0}
            onClick={() => {
              const provider = providers[0];
              setChain((prev) => [
                ...prev,
                {
                  provider_id: provider?.id ?? "",
                  model_id: firstModelId(provider),
                  reasoning_effort: null,
                  context_override: null,
                  allow_cross_provider: true,
                },
              ]);
            }}
          >
            Add fallback
          </Button>
        ) : null}
        <Button
          tone="primary"
          size="sm"
          disabled={save.pending || providers.length === 0}
          onClick={() => void submit()}
        >
          {save.pending ? "Saving…" : `Save ${meta.label.toLowerCase()} route`}
        </Button>
      </div>
    </section>
  );
}

function RoleEditors({
  roles,
  routes,
  providers,
  scope,
  scopeRef,
  maxEntries,
  showTuning,
  showCrossProvider,
  onSaved,
}: {
  roles: ProviderTierRole[];
  routes: TierRouteDto[];
  providers: ProviderSummaryDto[];
  scope: RouteScope;
  scopeRef: string;
  maxEntries: number;
  showTuning: boolean;
  showCrossProvider: boolean;
  onSaved: (message: string) => void;
}) {
  return (
    <>
      {roles.map((role) => {
        const rows = roleRows(routes, role);
        const signature = rows.map((row) => `${row.id}:${row.updated_at}`).join(",");
        const providerSeed = rows.length === 0 ? providers[0]?.id ?? "" : "saved";
        return (
          <RoleChainForm
            key={`${scope}:${scopeRef}:${role}:${signature}:${providerSeed}`}
            role={role}
            initialChain={toEntries(rows)}
            scope={scope}
            scopeRef={scopeRef}
            providers={providers}
            maxEntries={maxEntries}
            showTuning={showTuning}
            showCrossProvider={showCrossProvider}
            onSaved={onSaved}
          />
        );
      })}
    </>
  );
}

function DelegationOverview({
  routes,
  scope,
}: {
  routes: TierRouteDto[];
  scope: RouteScope;
}) {
  const roles = Object.keys(ROLE_META) as ProviderTierRole[];
  return (
    <div className="settings-stack settings-stack--lg">
      <Alert
        tone="info"
        title="Delegation follows tier routes"
        text={`Sessions use the ${scope === "project" ? "project" : "workspace"} tier chains. Leader delegates work to Specialist and Worker tiers; Reviewer stays independent.`}
      />
      {routes.length === 0 ? (
        <EmptyState
          icon="sitemap"
          title="No tier routes yet"
          text="Save a provider and model in Main model or Tier models to enable delegation."
        />
      ) : (
        <ul className="settings-list">
          {roles.map((role) => {
            const rows = roleRows(routes, role);
            if (rows.length === 0) return null;
            return (
              <li key={role} className="s-row s-row--card">
                <div className="s-row__copy">
                  <span className="s-row__title">{ROLE_META[role].label}</span>
                  <span className="s-row__desc">
                    {rows
                      .map((row) => `${row.provider_id} / ${row.model_id} (${row.priority === 0 ? "primary" : `fallback ${row.priority}`})`)
                      .join(" → ")}
                  </span>
                </div>
                <Tag tone={rows[0].priority === 0 ? "success" : "neutral"}>
                  {rows.length} route{rows.length === 1 ? "" : "s"}
                </Tag>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

export default function ModelPanel({ activeTab = 0 }: { activeTab?: number }) {
  const { available } = useHub();
  const { project, workspace } = useHubWorkspace();
  const [scopePreference, setScopePreference] = useState<RouteScope>("workspace");
  const scope: RouteScope = project && scopePreference === "project" ? "project" : "workspace";
  const scopeRef = scope === "project" && project ? project.id : workspace?.id ?? "";
  const enabled = available && !!workspace;

  const providersQuery = useHubQuery(
    "providers",
    () => hub.providerList(workspace?.id ?? ""),
    { enabled },
  );
  const routesQuery = useHubQuery(
    `tierRoutes:${scope}:${scopeRef}`,
    () => hub.tierRouteList(scope, scopeRef),
    { enabled: enabled && scopeRef !== "" },
  );

  const [notice, setNotice] = useState<string | null>(null);

  if (!workspace) {
    return (
      <Alert
        tone="info"
        title="No workspace selected"
        text="Select a workspace to configure models and tier routing."
      />
    );
  }

  const providers = providersQuery.data ?? [];
  const routes = routesQuery.data ?? [];
  const loading = (providersQuery.loading && !providersQuery.data) || (routesQuery.loading && !routesQuery.data);

  const onSaved = (message: string) => {
    setNotice(message);
    routesQuery.refresh();
  };

  return (
    <div className="settings-stack settings-stack--lg">
      {project ? (
        <div className="s-row s-row--line">
          <div className="s-row__copy">
            <span className="s-row__title">Routing scope</span>
            <span className="s-row__desc">
              Workspace routes are the default. Project routes override them for {project.name}.
            </span>
          </div>
          <div className="s-row__right">
            <div className="settings-inline" role="group" aria-label="Routing scope">
              <Button
                tone={scope === "workspace" ? "primary" : "secondary"}
                size="sm"
                onClick={() => setScopePreference("workspace")}
              >
                Workspace default
              </Button>
              <Button
                tone={scope === "project" ? "primary" : "secondary"}
                size="sm"
                onClick={() => setScopePreference("project")}
              >
                Project override
              </Button>
            </div>
          </div>
        </div>
      ) : null}
      {scope === "project" && routes.length === 0 && !routesQuery.loading ? (
        <Alert
          tone="info"
          title="No project override yet"
          text="Until you save a project chain, the workspace default applies to this project."
        />
      ) : null}
      {notice ? <Alert tone="success" title="Routing updated" text={notice} /> : null}
      {providersQuery.error ? (
        <HubErrorAlert error={providersQuery.error} onRetry={providersQuery.refresh} />
      ) : null}
      {routesQuery.error ? (
        <HubErrorAlert error={routesQuery.error} onRetry={routesQuery.refresh} />
      ) : null}
      {loading ? <LoadingLine label="Loading routing…" /> : null}
      {providers.length === 0 && providersQuery.data !== undefined ? (
        <Alert
          tone="warning"
          title="No providers available"
          text="Add a provider in Settings → Models & Cost → Providers before saving a route."
        />
      ) : null}

      {activeTab === 0 ? (
        <>
          <Alert
            tone="info"
            title="Heads up"
            text="Switching models mid-chat resets the prompt cache and re-reads the conversation at full input price."
          />
          <RoleEditors
            roles={["leader"]}
            routes={routes}
            providers={providers}
            scope={scope}
            scopeRef={scopeRef}
            maxEntries={1}
            showTuning
            showCrossProvider={false}
            onSaved={onSaved}
          />
        </>
      ) : null}
      {activeTab === 1 ? (
        <RoleEditors
          roles={["reviewer", "specialist", "worker"]}
          routes={routes}
          providers={providers}
          scope={scope}
          scopeRef={scopeRef}
          maxEntries={1}
          showTuning={false}
          showCrossProvider={false}
          onSaved={onSaved}
        />
      ) : null}
      {activeTab === 2 ? (
        <RoleEditors
          roles={["leader", "reviewer", "specialist", "worker"]}
          routes={routes}
          providers={providers}
          scope={scope}
          scopeRef={scopeRef}
          maxEntries={10}
          showTuning={false}
          showCrossProvider
          onSaved={onSaved}
        />
      ) : null}
      {activeTab === 3 ? (
        <RoleEditors
          roles={["browser_subagent", "memory_extractor"]}
          routes={routes}
          providers={providers}
          scope={scope}
          scopeRef={scopeRef}
          maxEntries={3}
          showTuning={false}
          showCrossProvider
          onSaved={onSaved}
        />
      ) : null}
      {activeTab >= 4 ? <DelegationOverview routes={routes} scope={scope} /> : null}
    </div>
  );
}
