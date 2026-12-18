"use client";

import { useMemo, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import EmptyState from "@/components/ui/EmptyState";
import Input from "@/components/ui/Input";
import Search from "@/components/ui/Search";
import Select from "@/components/ui/Select";
import StatusBadge from "@/components/ui/StatusBadge";
import Switch from "@/components/ui/Switch";
import Tabs from "@/components/ui/Tabs";
import Tag from "@/components/ui/Tag";
import { HubErrorAlert, LoadingLine } from "@/components/dashboard/HubStates";
import ReviewPolicyForm from "@/components/settings/ReviewPolicyForm";
import { hub, type SettingsScope } from "@/lib/hub/client";
import { useHub, useHubMutation, useHubQuery } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import {
  AGENT_COLOR_PALETTE,
  AGENT_NAME_SETS,
  CORE_TIERS,
  HIERARCHY_PRESETS,
  HIERARCHY_PROFILE_SETTING_KEY,
  TIER_LABEL,
  addAgentSlot,
  agentColorInk,
  applyNameSet,
  canRemoveOrDisableAgent,
  countEligibleReviewers,
  createPresetProfile,
  deriveInitials,
  parseHierarchyProfile,
  removeAgentSlot,
  updateAgentSlot,
  validReportingParents,
  type CoreTier,
  type HierarchyAgentSlot,
  type HierarchyPresetId,
  type HierarchyProfile,
  type HierarchyTierPolicy,
} from "@/lib/hierarchy/profile";

function HierarchyProfileWorkspace({
  initialProfile,
  scope,
  scopeId,
  scopeLabel,
  activeTab,
  projectId,
  workspaceId,
}: {
  initialProfile: HierarchyProfile;
  scope: SettingsScope;
  scopeId: string | null;
  scopeLabel: string;
  activeTab: number;
  projectId: string | null;
  workspaceId: string | null;
}) {
  const { available } = useHub();
  const agentsQuery = useHubQuery("agents", () => hub.agentList(), { enabled: available });
  const saveProfile = useHubMutation(async (next: HierarchyProfile) => {
    await hub.settingsSet(scope, scopeId, HIERARCHY_PROFILE_SETTING_KEY, next);
    return next;
  });

  const [profile, setProfile] = useState<HierarchyProfile>(initialProfile);
  const [notice, setNotice] = useState<string | null>(null);
  const [guardError, setGuardError] = useState<string | null>(null);

  // Roster filter & inline editor state
  const [tierFilterIndex, setTierFilterIndex] = useState(0);
  const [rosterSearch, setRosterSearch] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [addingAgent, setAddingAgent] = useState(false);

  // Add/Edit form fields
  const [draftName, setDraftName] = useState("");
  const [draftRole, setDraftRole] = useState("");
  const [draftTier, setDraftTier] = useState<CoreTier>("worker");
  const [draftColor, setDraftColor] = useState<string>(AGENT_COLOR_PALETTE[0]);
  const [draftParent, setDraftParent] = useState<string | "human">("human");
  const [draftProvider, setDraftProvider] = useState("");
  const [draftModel, setDraftModel] = useState("");
  const providersQuery = useHubQuery(
    "providers",
    () => hub.providerList(workspaceId ?? ""),
    { enabled: available && Boolean(workspaceId) },
  );
  const liveProviders = providersQuery.data ?? [];
  const selectedProvider = liveProviders.find((provider) => provider.id === draftProvider);
  const providerSelectOptions = [
    "Inherit tier default",
    ...liveProviders.map((provider) => provider.display_name),
    ...(draftProvider && !selectedProvider ? [draftProvider] : []),
  ];
  const providerSelectValue = selectedProvider
    ? selectedProvider.display_name
    : draftProvider || "Inherit tier default";
  const modelIds = selectedProvider?.models.map((model) => model.model_id) ?? [];
  const modelSelectOptions = [
    "Inherit tier default",
    ...modelIds,
    ...(draftModel && !modelIds.includes(draftModel) ? [draftModel] : []),
  ];
  const modelSelectValue = draftModel || "Inherit tier default";
  const [draftCapabilities, setDraftCapabilities] = useState("");
  const [draftInstructions, setDraftInstructions] = useState("");
  const [draftMaxTasks, setDraftMaxTasks] = useState("1");
  const [draftCanReview, setDraftCanReview] = useState(false);

  // Export/Import state
  const [importOpen, setImportOpen] = useState(false);
  const [importJson, setImportJson] = useState("");

  const persist = async (next: HierarchyProfile, message: string) => {
    setGuardError(null);
    setNotice(null);
    setProfile(next);
    const saved = await saveProfile.run(next);
    if (saved) setNotice(message);
  };

  const openNewAgentForm = () => {
    const defaultLeader =
      profile.agents.find((a) => a.tier === "leader" && a.enabled)?.id ?? "human";
    setEditingId(null);
    setAddingAgent(true);
    setDraftName("");
    setDraftRole("Worker Agent");
    setDraftTier("worker");
    setDraftColor(AGENT_COLOR_PALETTE[profile.agents.length % AGENT_COLOR_PALETTE.length]);
    setDraftParent(defaultLeader);
    setDraftProvider("");
    setDraftModel("");
    setDraftCapabilities("");
    setDraftInstructions("");
    setDraftMaxTasks("1");
    setDraftCanReview(false);
  };

  const openEditAgentForm = (slot: HierarchyAgentSlot) => {
    setAddingAgent(false);
    setEditingId(slot.id);
    setDraftName(slot.name);
    setDraftRole(slot.roleTitle);
    setDraftTier(slot.tier);
    setDraftColor(slot.color);
    setDraftParent(slot.reportsToId);
    setDraftProvider(slot.providerId ?? "");
    setDraftModel(slot.modelId ?? "");
    setDraftCapabilities(slot.capabilities.join(", "));
    setDraftInstructions(slot.instructions ?? "");
    setDraftMaxTasks(String(slot.maxConcurrentTasks));
    setDraftCanReview(Boolean(slot.canReviewOverride));
  };

  const submitAgentForm = async () => {
    if (!draftName.trim()) {
      setGuardError("Enter an agent name.");
      return;
    }
    const caps = draftCapabilities
      .split(",")
      .map((item) => item.trim())
      .filter(Boolean);
    const maxTasks = Math.max(1, Number.parseInt(draftMaxTasks, 10) || 1);

    if (addingAgent) {
      const next = addAgentSlot(profile, {
        name: draftName,
        tier: draftTier,
        roleTitle: draftRole,
        reportsToId: draftParent,
        color: draftColor,
        providerId: draftProvider,
        modelId: draftModel,
        instructions: draftInstructions,
        capabilities: caps,
      });
      setAddingAgent(false);
      await persist(next, `Added ${draftName.trim()} to ${TIER_LABEL[draftTier]} tier.`);
      return;
    }

    if (editingId) {
      const next = updateAgentSlot(profile, editingId, {
        name: draftName,
        roleTitle: draftRole,
        tier: draftTier,
        color: draftColor,
        reportsToId: draftParent,
        providerId: draftProvider.trim() || undefined,
        modelId: draftModel.trim() || undefined,
        instructions: draftInstructions.trim() || undefined,
        capabilities: caps,
        maxConcurrentTasks: maxTasks,
        canReviewOverride: draftCanReview,
      });
      setEditingId(null);
      await persist(next, `Updated ${draftName.trim()}.`);
    }
  };

  const handleToggleAgent = async (slot: HierarchyAgentSlot, enabled: boolean) => {
    if (!enabled) {
      const check = canRemoveOrDisableAgent(profile, slot.id);
      if (!check.allowed) {
        setGuardError(check.reason);
        return;
      }
    }
    const next = updateAgentSlot(profile, slot.id, { enabled });
    await persist(next, `${slot.name} ${enabled ? "enabled" : "paused"}.`);
  };

  const handleRemoveAgent = async (slot: HierarchyAgentSlot) => {
    const check = canRemoveOrDisableAgent(profile, slot.id);
    if (!check.allowed) {
      setGuardError(check.reason);
      return;
    }
    const next = removeAgentSlot(profile, slot.id);
    if (editingId === slot.id) setEditingId(null);
    await persist(next, `Removed ${slot.name}.`);
  };

  const handleToggleTierPerm = async (
    tier: CoreTier,
    perm: keyof HierarchyTierPolicy["permissions"],
    value: boolean,
  ) => {
    const next: HierarchyProfile = {
      ...profile,
      tiers: {
        ...profile.tiers,
        [tier]: {
          ...profile.tiers[tier],
          permissions: {
            ...profile.tiers[tier].permissions,
            [perm]: value,
          },
        },
      },
    };
    await persist(next, `Updated ${TIER_LABEL[tier]} tier permissions.`);
  };

  const handleSelectPreset = async (presetId: HierarchyPresetId) => {
    const next = createPresetProfile(presetId, profile.nameSet);
    setEditingId(null);
    setAddingAgent(false);
    await persist(next, `Switched hierarchy profile to ${next.name}.`);
  };

  const handleImportJson = async () => {
    try {
      const parsed = JSON.parse(importJson);
      const next = parseHierarchyProfile(parsed);
      setImportOpen(false);
      setImportJson("");
      await persist(next, `Imported hierarchy profile "${next.name}".`);
    } catch {
      setGuardError("Invalid JSON. Paste a valid exported HierarchyProfile JSON.");
    }
  };

  const activeAgents = profile.agents.filter((a) => a.enabled);
  const reviewerCount = countEligibleReviewers(profile);
  const maxParallelWorkers = profile.tiers.worker.maxConcurrentAgents;
  const connectedCount = (agentsQuery.data ?? []).filter((a) => a.status === "active").length;

  const filterTabs: { label: string; tier: CoreTier | "all" }[] = [
    { label: `All (${profile.agents.length})`, tier: "all" },
    ...CORE_TIERS.map((tier) => ({
      label: `${TIER_LABEL[tier]}s (${profile.agents.filter((a) => a.tier === tier).length})`,
      tier,
    })),
  ];
  const activeTierFilter = filterTabs[tierFilterIndex]?.tier ?? "all";

  const filteredAgents = useMemo(() => {
    const needle = rosterSearch.trim().toLowerCase();
    return profile.agents.filter((slot) => {
      if (activeTierFilter !== "all" && slot.tier !== activeTierFilter) return false;
      if (!needle) return true;
      return (
        slot.name.toLowerCase().includes(needle) ||
        slot.roleTitle.toLowerCase().includes(needle) ||
        slot.handle.toLowerCase().includes(needle) ||
        slot.capabilities.some((c) => c.toLowerCase().includes(needle))
      );
    });
  }, [activeTierFilter, profile.agents, rosterSearch]);

  const parentChoices = validReportingParents(profile, editingId ?? "__new__", draftTier);
  const parentLabels = parentChoices.map((p) => p.label);
  const currentParentLabel =
    parentChoices.find((p) => p.id === draftParent)?.label ?? parentLabels[0] ?? "Level 0 · Human Sovereign";

  const nameSetIndex = Math.max(
    0,
    AGENT_NAME_SETS.findIndex((s) => s.value === profile.nameSet),
  );

  return (
    <div className="settings-stack settings-stack--lg">
      {saveProfile.error ? <HubErrorAlert error={saveProfile.error} /> : null}
      {guardError ? <Alert tone="warning" title="Chain-of-command guard" text={guardError} /> : null}
      {notice ? <Alert tone="success" title="Hierarchy saved" text={notice} /> : null}

      {/* TAB 0: OVERVIEW & PRESETS */}
      {activeTab === 0 ? (
        <>
          <div className="hierarchy-banner">
            <div className="hierarchy-banner__id">
              <span className="hierarchy-banner__mark">{profile.initials}</span>
              <div className="hierarchy-banner__copy">
                <div className="hierarchy-banner__title-row">
                  <strong>{profile.name}</strong>
                  <Tag tone="sun">{profile.presetOrigin}</Tag>
                  <Tag tone="neutral">{scopeLabel}</Tag>
                </div>
                <span className="s-row__desc">
                  Name set: {profile.nameSet} · Default reviewer: {profile.reviewerDefaultTier} ·
                  Escalation after {profile.rejectionLoopThreshold} rejections
                </span>
              </div>
            </div>
            <div className="settings-actions">
              <Button
                tone="secondary"
                size="sm"
                onClick={() => {
                  void navigator.clipboard?.writeText(JSON.stringify(profile, null, 2));
                  setNotice("Copied HierarchyProfile JSON to clipboard.");
                }}
              >
                Export JSON
              </Button>
              <Button tone="secondary" size="sm" onClick={() => setImportOpen((v) => !v)}>
                Import JSON
              </Button>
            </div>
          </div>

          <div className="hierarchy-kpi-grid">
            <div className="session-metric">
              <span className="session-metric__label">Active tiers</span>
              <strong className="session-metric__value">{CORE_TIERS.length}</strong>
              <span className="session-metric__meta">Anchored at Human L0</span>
            </div>
            <div className="session-metric">
              <span className="session-metric__label">Configured agents</span>
              <strong className="session-metric__value">{activeAgents.length}</strong>
              <span className="session-metric__meta">{connectedCount} live Hub tokens</span>
            </div>
            <div className="session-metric">
              <span className="session-metric__label">Reviewers</span>
              <strong className="session-metric__value">{reviewerCount}</strong>
              <span className="session-metric__meta">Self-review blocked</span>
            </div>
            <div className="session-metric">
              <span className="session-metric__label">Max parallel workers</span>
              <strong className="session-metric__value">{maxParallelWorkers}</strong>
              <span className="session-metric__meta">Isolated Git worktrees</span>
            </div>
          </div>

          {importOpen ? (
            <section className="hierarchy-card">
              <h3 className="settings-section-label">IMPORT HIERARCHY JSON</h3>
              <textarea
                aria-label="Hierarchy profile JSON"
                className="h-textarea"
                rows={6}
                placeholder='{"name": "My Hierarchy", ...}'
                value={importJson}
                onChange={(e) => setImportJson(e.target.value)}
              />
              <div className="settings-actions">
                <Button tone="primary" size="sm" disabled={!importJson.trim()} onClick={() => void handleImportJson()}>
                  Apply imported profile
                </Button>
                <Button tone="ghost" size="sm" onClick={() => setImportOpen(false)}>
                  Cancel
                </Button>
              </div>
            </section>
          ) : null}

          <section className="settings-section">
            <h3 className="settings-section-label">PROFILE IDENTITY</h3>
            <div className="s-row s-row--line settings-field-row">
              <div className="s-row__copy">
                <span className="s-row__title">Hierarchy profile name</span>
                <span className="s-row__desc">Displayed in workspace & session headers.</span>
              </div>
              <div className="settings-field-editor__line">
                <Input
                  label="Profile name"
                  value={profile.name}
                  onChange={(e) =>
                    setProfile((prev) => ({
                      ...prev,
                      name: e.target.value,
                      initials: deriveInitials(e.target.value),
                    }))
                  }
                />
                <Button
                  tone="secondary"
                  size="sm"
                  disabled={saveProfile.pending}
                  onClick={() => void persist(profile, `Renamed profile to ${profile.name}.`)}
                >
                  Save
                </Button>
              </div>
            </div>
          </section>

          <section className="settings-section">
            <h3 className="settings-section-label">STARTER PRESETS</h3>
            <div className="hierarchy-preset-grid">
              {HIERARCHY_PRESETS.map((preset) => {
                const isCurrent = profile.presetOrigin === preset.id;
                return (
                  <div
                    key={preset.id}
                    className={`hierarchy-preset-card${isCurrent ? " is-active" : ""}`}
                  >
                    <div className="hierarchy-preset-card__head">
                      <strong>{preset.name}</strong>
                      {isCurrent ? <Tag tone="sun">Active</Tag> : null}
                    </div>
                    <p className="s-row__desc">{preset.summary}</p>
                    <Button
                      tone={isCurrent ? "secondary" : "primary"}
                      size="sm"
                      disabled={saveProfile.pending}
                      onClick={() => void handleSelectPreset(preset.id)}
                    >
                      {isCurrent ? "Reset to preset" : "Use preset"}
                    </Button>
                  </div>
                );
              })}
            </div>
          </section>
        </>
      ) : null}

      {/* TAB 1: STRUCTURE & CHAIN OF COMMAND */}
      {activeTab === 1 ? (
        <>
          <section className="hierarchy-tree" aria-label="Chain of command tree">
            <div className="hierarchy-tree__root">
              <div className="hierarchy-tree__node-copy">
                <strong>Level 0 · Human Sovereign</strong>
                <span className="s-row__desc">
                  Approves plans, authorizes Change Orders, holds immutable override authority.
                </span>
              </div>
              <StatusBadge status="approved">Protected</StatusBadge>
            </div>
            {CORE_TIERS.map((tier, idx) => {
              const policy = profile.tiers[tier];
              const members = profile.agents.filter((a) => a.tier === tier);
              return (
                <div key={tier} className="hierarchy-tier-card">
                  <div className="hierarchy-tier-card__head">
                    <div className="hierarchy-tree__node-copy">
                      <div className="hierarchy-banner__title-row">
                        <strong>
                          Level {idx + 1} · {policy.displayName} Tier
                        </strong>
                        <Tag tone="neutral">{members.length} slots</Tag>
                        <Tag tone="sun">Escalates → {policy.escalationTarget}</Tag>
                      </div>
                      <span className="s-row__desc">
                        {members.length
                          ? members.map((m) => `${m.name} (${m.roleTitle})`).join(" · ")
                          : "No agents assigned to this tier yet."}
                      </span>
                    </div>
                    <div className="hierarchy-tier-card__concurrency">
                      <Select
                        size="sm"
                        label="Max concurrent"
                        options={["1", "2", "3", "4", "6", "8"]}
                        value={String(policy.maxConcurrentAgents)}
                        onChange={(val) => {
                          const next: HierarchyProfile = {
                            ...profile,
                            tiers: {
                              ...profile.tiers,
                              [tier]: {
                                ...policy,
                                maxConcurrentAgents: Number(val) || 1,
                              },
                            },
                          };
                          void persist(next, `${policy.displayName} concurrency set to ${val}.`);
                        }}
                      />
                    </div>
                  </div>
                  <div className="hierarchy-perm-grid">
                    {(
                      [
                        ["canDecomposeSpec", "Decompose spec"],
                        ["canApproveReview", "Approve reviews"],
                        ["canSyncLiveMap", "Sync Live Map"],
                        ["canProposeChangeOrder", "Propose Change Orders"],
                        ["canTagAgents", "@mention agents"],
                        ["allowExternalMcp", "Allow external MCP"],
                      ] as const
                    ).map(([permKey, label]) => (
                      <label key={permKey} className="hierarchy-perm-row">
                        <Switch
                          aria-label={`${policy.displayName}: ${label}`}
                          checked={policy.permissions[permKey]}
                          disabled={saveProfile.pending}
                          onChange={(checked) => void handleToggleTierPerm(tier, permKey, checked)}
                        />
                        <span>{label}</span>
                      </label>
                    ))}
                  </div>
                </div>
              );
            })}
          </section>
        </>
      ) : null}

      {/* TAB 2: AGENT ROSTER & IDENTITIES (AURER-INSPIRED) */}
      {activeTab === 2 ? (
        <>
          <section className="hierarchy-card">
            <div className="hierarchy-card__head">
              <div>
                <h3 className="settings-section-label">AGENT NAME SET</h3>
                <p className="s-row__desc">
                  Themed identity pools (inspired by Aurer) applied across Group Chat, Canvas badges, and Audit Logs.
                </p>
              </div>
              <Button
                tone="secondary"
                size="sm"
                disabled={saveProfile.pending}
                onClick={() =>
                  void persist(
                    applyNameSet(profile, profile.nameSet === "custom" ? "default" : profile.nameSet),
                    "Reset agent names to set defaults.",
                  )
                }
              >
                Reset names
              </Button>
            </div>
            <Tabs
              size="sm"
              items={AGENT_NAME_SETS.map((s) => s.label)}
              value={nameSetIndex}
              onChange={(idx) => {
                const chosen = AGENT_NAME_SETS[idx]?.value ?? "default";
                void persist(applyNameSet(profile, chosen), `Switched name set to ${AGENT_NAME_SETS[idx]?.label}.`);
              }}
              ariaLabel="Agent name set"
            />
          </section>

          <div className="hierarchy-roster-toolbar">
            <Tabs
              size="sm"
              items={filterTabs.map((t) => t.label)}
              value={tierFilterIndex}
              onChange={setTierFilterIndex}
              ariaLabel="Filter agents by tier"
            />
            <div className="hierarchy-roster-toolbar__right">
              <Search
                placeholder="Search agents or skills…"
                value={rosterSearch}
                onChange={setRosterSearch}
                shortcut=""
                size="sm"
                radius="sm"
              />
              <Button tone="primary" size="sm" onClick={openNewAgentForm}>
                + Add agent
              </Button>
            </div>
          </div>

          {addingAgent || editingId ? (
            <section className="hierarchy-card" aria-label={addingAgent ? "Add agent" : "Customize agent"}>
              <div className="hierarchy-card__head">
                <h3 className="settings-section-label">
                  {addingAgent ? "NEW AGENT SLOT" : `CUSTOMIZE ${draftName || "AGENT"}`}
                </h3>
                <Button
                  tone="ghost"
                  size="sm"
                  onClick={() => {
                    setAddingAgent(false);
                    setEditingId(null);
                  }}
                >
                  Cancel
                </Button>
              </div>
              <div className="settings-form-grid">
                <Input
                  label="Agent name"
                  placeholder="e.g. Hypatia"
                  value={draftName}
                  onChange={(e) => setDraftName(e.target.value)}
                />
                <Input
                  label="Role title"
                  placeholder="e.g. Backend Reviewer"
                  value={draftRole}
                  onChange={(e) => setDraftRole(e.target.value)}
                />
                <Select
                  label="Core tier"
                  options={CORE_TIERS.map((t) => TIER_LABEL[t])}
                  value={TIER_LABEL[draftTier]}
                  onChange={(label) => {
                    const nextTier = CORE_TIERS.find((t) => TIER_LABEL[t] === label) ?? "worker";
                    setDraftTier(nextTier);
                    const allowed = validReportingParents(profile, editingId ?? "__new__", nextTier);
                    if (!allowed.some((p) => p.id === draftParent)) {
                      setDraftParent(allowed[allowed.length - 1]?.id ?? "human");
                    }
                  }}
                />
                <Select
                  label="Reports to"
                  options={parentLabels}
                  value={currentParentLabel}
                  onChange={(label) => {
                    const found = parentChoices.find((p) => p.label === label);
                    if (found) setDraftParent(found.id);
                  }}
                />
                <Select
                  label="Provider override (optional)"
                  options={providerSelectOptions}
                  value={providerSelectValue}
                  onChange={(label) => {
                    if (label === "Inherit tier default") {
                      setDraftProvider("");
                      setDraftModel("");
                      return;
                    }
                    const next = liveProviders.find((provider) => provider.display_name === label);
                    if (!next) {
                      setDraftProvider(label);
                      return;
                    }
                    setDraftProvider(next.id);
                    if (!next.models.some((model) => model.model_id === draftModel)) {
                      setDraftModel("");
                    }
                  }}
                />
                <Select
                  label="Model override (optional)"
                  options={modelSelectOptions}
                  value={modelSelectValue}
                  disabled={!selectedProvider && !draftModel}
                  onChange={(modelId) =>
                    setDraftModel(modelId === "Inherit tier default" ? "" : modelId)
                  }
                />
                <Input
                  label="Capabilities (comma separated)"
                  placeholder="rust, testing, canvas_sync"
                  value={draftCapabilities}
                  onChange={(e) => setDraftCapabilities(e.target.value)}
                />
                <Input
                  label="Max concurrent tasks"
                  type="number"
                  min={1}
                  max={8}
                  value={draftMaxTasks}
                  onChange={(e) => setDraftMaxTasks(e.target.value)}
                />
              </div>
              <div className="hierarchy-color-row">
                <span className="h-input__label">Accent color</span>
                <div className="hierarchy-swatches">
                  {AGENT_COLOR_PALETTE.map((hex) => (
                    <button
                      key={hex}
                      type="button"
                      aria-label={`Color ${hex}`}
                      aria-pressed={draftColor.toUpperCase() === hex}
                      className={`hierarchy-swatch${draftColor.toUpperCase() === hex ? " is-selected" : ""}`}
                      style={{ backgroundColor: hex, color: agentColorInk(hex) }}
                      onClick={() => setDraftColor(hex)}
                    >
                      {draftColor.toUpperCase() === hex ? "✓" : ""}
                    </button>
                  ))}
                </div>
              </div>
              <div className="settings-section">
                <label className="h-input__label" htmlFor="agent-persona-instructions">
                  Persona instructions (layered onto global + tier + SKILL.md)
                </label>
                <textarea
                  id="agent-persona-instructions"
                  className="h-textarea hierarchy-textarea-sm"
                  rows={3}
                  placeholder="Optional persona guidance when this agent runs…"
                  value={draftInstructions}
                  onChange={(e) => setDraftInstructions(e.target.value)}
                />
              </div>
              <div className="settings-inline">
                <Switch
                  aria-label="Allow this agent to review tasks"
                  checked={draftCanReview}
                  onChange={setDraftCanReview}
                />
                <span className="s-row__desc">
                  Grant reviewer override (Hub still blocks self-review on the agent&apos;s own work)
                </span>
              </div>
              <div className="settings-actions">
                <Button tone="primary" size="sm" disabled={saveProfile.pending} onClick={() => void submitAgentForm()}>
                  {addingAgent ? "Add agent" : "Save agent"}
                </Button>
              </div>
            </section>
          ) : null}

          {filteredAgents.length === 0 ? (
            <EmptyState
              icon="user"
              title="No matching agents"
              text="Add a custom agent or clear the tier filter."
            />
          ) : (
            <div className="hierarchy-roster-list">
              {filteredAgents.map((slot) => {
                const parentName =
                  slot.reportsToId === "human"
                    ? "Human Sovereign"
                    : profile.agents.find((a) => a.id === slot.reportsToId)?.name ?? "Human Sovereign";
                const guard = canRemoveOrDisableAgent(profile, slot.id);
                return (
                  <div key={slot.id} className="hierarchy-agent-row">
                    <span
                      className="hierarchy-agent-avatar"
                      style={{ backgroundColor: slot.color, color: agentColorInk(slot.color) }}
                    >
                      {deriveInitials(slot.name)}
                    </span>
                    <div className="hierarchy-agent-row__copy">
                      <div className="hierarchy-banner__title-row">
                        <strong>{slot.name}</strong>
                        <span className="right-pane__mono">{slot.handle}</span>
                        <Tag tone={slot.tier === "leader" ? "sun" : "neutral"}>{TIER_LABEL[slot.tier]}</Tag>
                        {slot.modelId ? <Tag tone="neutral">{slot.modelId}</Tag> : null}
                        {slot.instructions ? <Tag tone="neutral">Persona</Tag> : null}
                      </div>
                      <span className="s-row__desc">
                        {slot.roleTitle} · Reports to {parentName}
                        {slot.capabilities.length ? ` · ${slot.capabilities.join(", ")}` : ""}
                      </span>
                    </div>
                    <div className="hierarchy-agent-row__actions">
                      <Switch
                        aria-label={`Toggle ${slot.name}`}
                        checked={slot.enabled}
                        disabled={saveProfile.pending}
                        onChange={(checked) => void handleToggleAgent(slot, checked)}
                      />
                      <Button tone="secondary" size="sm" onClick={() => openEditAgentForm(slot)}>
                        Customize
                      </Button>
                      <Button
                        tone="ghost"
                        size="sm"
                        disabled={!guard.allowed || saveProfile.pending}
                        title={guard.allowed ? `Remove ${slot.name}` : guard.reason}
                        onClick={() => void handleRemoveAgent(slot)}
                      >
                        {guard.allowed ? "Remove" : "Protected"}
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </>
      ) : null}

      {/* TAB 3: REVIEW & ESCALATION POLICIES */}
      {activeTab === 3 ? (
        <div className="settings-stack settings-stack--lg">
          <Alert
            tone="info"
            title="Mandatory self-review isolation"
            text="Reviewers default to the Leader tier and can be overridden at workspace, project, stage, phase, or task scope. The Hub always blocks an agent from approving its own work."
          />
          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Default reviewer tier</span>
              <span className="s-row__desc">Tier assigned when a new task enters in_review.</span>
            </div>
            <div className="hierarchy-tier-card__concurrency">
              <Select
                size="sm"
                options={["Leader", "Reviewer", "Human"]}
                value={
                  profile.reviewerDefaultTier === "human"
                    ? "Human"
                    : TIER_LABEL[profile.reviewerDefaultTier]
                }
                onChange={(label) => {
                  const nextTier =
                    label === "Human"
                      ? "human"
                      : label === "Reviewer"
                        ? "reviewer"
                        : "leader";
                  void persist(
                    { ...profile, reviewerDefaultTier: nextTier },
                    `Default reviewer tier set to ${label}.`,
                  );
                }}
              />
            </div>
          </div>
          <div className="s-row s-row--line">
            <div className="s-row__copy">
              <span className="s-row__title">Rejection-loop escalation threshold</span>
              <span className="s-row__desc">
                Auto-escalate to Leader / Human Sovereign after this many rejections.
              </span>
            </div>
            <div className="hierarchy-tier-card__concurrency">
              <Select
                size="sm"
                options={["2", "3", "4", "5"]}
                value={String(profile.rejectionLoopThreshold)}
                onChange={(val) =>
                  void persist(
                    { ...profile, rejectionLoopThreshold: Number(val) || 3 },
                    `Escalation threshold set to ${val} rejections.`,
                  )
                }
              />
            </div>
          </div>
          {projectId ? (
            <ReviewPolicyForm scope="project" scopeRef={projectId} />
          ) : null}
          {workspaceId ? (
            <ReviewPolicyForm scope="workspace" scopeRef={workspaceId} />
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

export default function HierarchySettingsPanel({ activeTab }: { activeTab: number }) {
  const { available } = useHub();
  const { workspace, project } = useHubWorkspace();
  const [useProjectScope, setUseProjectScope] = useState(false);

  const scope: SettingsScope = useProjectScope && project ? "project" : workspace ? "workspace" : "computer";
  const scopeId = scope === "project" ? (project?.id ?? null) : scope === "workspace" ? (workspace?.id ?? null) : null;
  const scopeLabel =
    scope === "project" && project
      ? `Project · ${project.name}`
      : scope === "workspace" && workspace
        ? `Workspace · ${workspace.name}`
        : "Computer default";

  const key = `settings:${scope}:${scopeId ?? "null"}:${HIERARCHY_PROFILE_SETTING_KEY}`;
  const query = useHubQuery(
    key,
    () => hub.settingsGet(scope, scopeId, HIERARCHY_PROFILE_SETTING_KEY),
    { enabled: available },
  );

  if (!available) return null;
  if (query.loading && query.data === undefined) return <LoadingLine label="Loading hierarchy profile…" />;
  if (query.error) return <HubErrorAlert error={query.error} onRetry={query.refresh} />;

  const initialProfile = parseHierarchyProfile(query.data);

  return (
    <div className="settings-stack">
      {project && workspace ? (
        <div className="hierarchy-scope-bar">
          <span className="s-row__desc">Applies to:</span>
          <Tabs
            size="sm"
            items={[`Workspace (${workspace.name})`, `Project (${project.name})`]}
            value={useProjectScope ? 1 : 0}
            onChange={(idx) => setUseProjectScope(idx === 1)}
            ariaLabel="Hierarchy settings scope"
          />
        </div>
      ) : null}
      <HierarchyProfileWorkspace
        key={`${scope}:${scopeId ?? "null"}`}
        initialProfile={initialProfile}
        scope={scope}
        scopeId={scopeId}
        scopeLabel={scopeLabel}
        activeTab={activeTab}
        projectId={project?.id ?? null}
        workspaceId={workspace?.id ?? null}
      />
    </div>
  );
}
