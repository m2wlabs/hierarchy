/**
 * Hierarchy profile, tier structure, and named agent roster model.
 *
 * Persisted via Hub `settings_set` (`scope: "workspace" | "project"`, key `"hierarchy.profile"`).
 * Inspired by Aurer Studio's `lib/ai/agents.ts` and `components/studio/settings/OrganizationSections.tsx`.
 */

export type CoreTier = "leader" | "reviewer" | "specialist" | "worker";

export type AgentNameSetId =
  | "default"
  | "artists"
  | "philosophers"
  | "inventors"
  | "wizards"
  | "scientists"
  | "custom";

export type HierarchyPresetId = "solo-fast" | "standard" | "enterprise" | "custom";

export interface HierarchyTierPolicy {
  tier: CoreTier;
  displayName: string;
  defaultProviderId?: string;
  defaultModelId?: string;
  maxConcurrentAgents: number;
  minTrustState: "unverified" | "verified";
  permissions: {
    canDecomposeSpec: boolean;
    canApproveReview: boolean;
    canSyncLiveMap: boolean;
    canProposeChangeOrder: boolean;
    canTagAgents: boolean;
    allowExternalMcp: boolean;
  };
  escalationTarget: CoreTier | "human";
}

export interface HierarchyAgentSlot {
  id: string;
  name: string;
  handle: string;
  color: string;
  tier: CoreTier;
  roleTitle: string;
  squad?: string;
  reportsToId: string | "human";
  providerId?: string;
  modelId?: string;
  instructions?: string;
  capabilities: string[];
  skillSlugs: string[];
  maxConcurrentTasks: number;
  canReviewOverride?: boolean;
  enabled: boolean;
}

export interface HierarchyProfile {
  id: string;
  name: string;
  initials: string;
  presetOrigin: HierarchyPresetId;
  nameSet: AgentNameSetId;
  reviewerDefaultTier: CoreTier | "human";
  allowHumanReviewerOverride: boolean;
  rejectionLoopThreshold: number;
  tiers: Record<CoreTier, HierarchyTierPolicy>;
  agents: HierarchyAgentSlot[];
}

export const HIERARCHY_PROFILE_SETTING_KEY = "hierarchy.profile";

export const CORE_TIERS: readonly CoreTier[] = [
  "leader",
  "reviewer",
  "specialist",
  "worker",
];

export const TIER_RANK: Record<CoreTier, number> = {
  leader: 1,
  reviewer: 2,
  specialist: 2,
  worker: 3,
};

export const TIER_LABEL: Record<CoreTier, string> = {
  leader: "Leader",
  reviewer: "Reviewer",
  specialist: "Specialist",
  worker: "Worker",
};

export const AGENT_COLOR_PALETTE = [
  "#001010",
  "#2C6C8A",
  "#46B872",
  "#D58810",
  "#DD300F",
  "#6366F1",
  "#14B8A6",
  "#A855F7",
  "#EC4899",
  "#0EA5E9",
  "#2563EB",
  "#65A30D",
] as const;

export const AGENT_NAME_SETS: readonly { value: AgentNameSetId; label: string }[] = [
  { value: "default", label: "Default" },
  { value: "artists", label: "Artists" },
  { value: "philosophers", label: "Philosophers" },
  { value: "inventors", label: "Inventors" },
  { value: "wizards", label: "Wizards" },
  { value: "scientists", label: "Scientists" },
  { value: "custom", label: "Custom" },
];

type PresetNameSet = Exclude<AgentNameSetId, "custom">;

export const PRESET_AGENT_NAMES: Record<PresetNameSet, readonly string[]> = {
  default: ["Phantom", "Drift", "Flare", "Onyx", "Nova", "Hex", "Echo", "Mirage"],
  artists: ["Klimt", "Kahlo", "Matisse", "Turner", "Hokusai", "Kusama", "Rothko", "Dali"],
  philosophers: ["Socrates", "Hypatia", "Diotima", "Epictetus", "Avicenna", "Zhuangzi", "Arendt", "Spinoza"],
  inventors: ["Lovelace", "Tesla", "Franklin", "Gutenberg", "Babbage", "Lamarr", "Nobel", "Daguerre"],
  wizards: ["Merlin", "Circe", "Morgana", "Prospero", "Taliesin", "Nimue", "Azrael", "Albus"],
  scientists: ["Curie", "Turing", "Hopper", "Galileo", "Darwin", "Einstein", "Raman", "Noether"],
};

export const HIERARCHY_PRESETS: readonly {
  id: HierarchyPresetId;
  name: string;
  summary: string;
}[] = [
  {
    id: "solo-fast",
    name: "Solo Fast",
    summary: "1 Leader (also reviews) + 2 Workers for fast, low-cost runs.",
  },
  {
    id: "standard",
    name: "Standard Engineering",
    summary: "1 Leader + 1 Independent Reviewer + 1 Specialist + 3 Workers.",
  },
  {
    id: "enterprise",
    name: "Strict Enterprise",
    summary: "2 Domain Leaders + 2 Reviewers + 2 Specialists + 4 Workers.",
  },
  {
    id: "custom",
    name: "Custom",
    summary: "Blank starter anchored at Level 0 Human Sovereign + 1 Leader.",
  },
];

export function agentColorInk(colorHex: string): "#FFFFFF" | "#001010" {
  const match = /^#?([0-9a-f]{6})$/i.exec(colorHex.trim());
  if (!match) return "#FFFFFF";
  const value = Number.parseInt(match[1], 16);
  const linear = (channel: number) => {
    const s = channel / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  const luminance =
    0.2126 * linear((value >> 16) & 0xff) +
    0.7152 * linear((value >> 8) & 0xff) +
    0.0722 * linear(value & 0xff);
  return luminance > 0.45 ? "#001010" : "#FFFFFF";
}

export function deriveInitials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "HR";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return `${parts[0][0]}${parts[parts.length - 1][0]}`.toUpperCase();
}

export function slugifyHandle(name: string): string {
  const base = name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  return `@${base || "agent"}`;
}

function defaultTiers(): Record<CoreTier, HierarchyTierPolicy> {
  return {
    leader: {
      tier: "leader",
      displayName: "Leader",
      maxConcurrentAgents: 2,
      minTrustState: "verified",
      permissions: {
        canDecomposeSpec: true,
        canApproveReview: true,
        canSyncLiveMap: true,
        canProposeChangeOrder: true,
        canTagAgents: true,
        allowExternalMcp: false,
      },
      escalationTarget: "human",
    },
    reviewer: {
      tier: "reviewer",
      displayName: "Reviewer",
      maxConcurrentAgents: 2,
      minTrustState: "verified",
      permissions: {
        canDecomposeSpec: false,
        canApproveReview: true,
        canSyncLiveMap: false,
        canProposeChangeOrder: false,
        canTagAgents: true,
        allowExternalMcp: false,
      },
      escalationTarget: "leader",
    },
    specialist: {
      tier: "specialist",
      displayName: "Specialist",
      maxConcurrentAgents: 2,
      minTrustState: "verified",
      permissions: {
        canDecomposeSpec: false,
        canApproveReview: false,
        canSyncLiveMap: false,
        canProposeChangeOrder: false,
        canTagAgents: true,
        allowExternalMcp: true,
      },
      escalationTarget: "leader",
    },
    worker: {
      tier: "worker",
      displayName: "Worker",
      maxConcurrentAgents: 4,
      minTrustState: "unverified",
      permissions: {
        canDecomposeSpec: false,
        canApproveReview: false,
        canSyncLiveMap: false,
        canProposeChangeOrder: false,
        canTagAgents: true,
        allowExternalMcp: true,
      },
      escalationTarget: "reviewer",
    },
  };
}

function makeSlot(
  id: string,
  name: string,
  index: number,
  tier: CoreTier,
  roleTitle: string,
  reportsToId: string | "human",
  capabilities: string[],
  squad?: string,
): HierarchyAgentSlot {
  return {
    id,
    name,
    handle: slugifyHandle(name),
    color: AGENT_COLOR_PALETTE[index % AGENT_COLOR_PALETTE.length],
    tier,
    roleTitle,
    squad,
    reportsToId,
    capabilities,
    skillSlugs: [],
    maxConcurrentTasks: tier === "worker" ? 1 : 2,
    enabled: true,
  };
}

export function createPresetProfile(
  preset: HierarchyPresetId,
  nameSet: AgentNameSetId = "default",
): HierarchyProfile {
  const names = nameSet === "custom" ? PRESET_AGENT_NAMES.default : PRESET_AGENT_NAMES[nameSet];
  const pick = (i: number) => names[i % names.length];
  const tiers = defaultTiers();

  if (preset === "solo-fast") {
    tiers.leader.maxConcurrentAgents = 1;
    tiers.worker.maxConcurrentAgents = 2;
    tiers.worker.escalationTarget = "leader";
    return {
      id: "preset-solo-fast",
      name: "Solo Fast",
      initials: "SF",
      presetOrigin: "solo-fast",
      nameSet,
      reviewerDefaultTier: "leader",
      allowHumanReviewerOverride: true,
      rejectionLoopThreshold: 3,
      tiers,
      agents: [
        makeSlot("slot-leader-1", pick(0), 0, "leader", "Lead Architect & Reviewer", "human", ["architecture", "review", "canvas_sync"]),
        makeSlot("slot-worker-1", pick(1), 1, "worker", "Implementation Worker", "slot-leader-1", ["typescript", "rust"]),
        makeSlot("slot-worker-2", pick(2), 2, "worker", "Testing Worker", "slot-leader-1", ["vitest", "cargo_test"]),
      ],
    };
  }

  if (preset === "enterprise") {
    tiers.leader.maxConcurrentAgents = 2;
    tiers.reviewer.maxConcurrentAgents = 2;
    tiers.specialist.maxConcurrentAgents = 2;
    tiers.worker.maxConcurrentAgents = 4;
    return {
      id: "preset-enterprise",
      name: "Strict Enterprise",
      initials: "SE",
      presetOrigin: "enterprise",
      nameSet,
      reviewerDefaultTier: "reviewer",
      allowHumanReviewerOverride: true,
      rejectionLoopThreshold: 3,
      tiers,
      agents: [
        makeSlot("slot-leader-1", pick(0), 0, "leader", "Architecture Lead", "human", ["architecture", "canvas_sync"], "Core"),
        makeSlot("slot-leader-2", pick(1), 1, "leader", "Security & Policy Lead", "human", ["security_audit", "hooks"], "Security"),
        makeSlot("slot-reviewer-1", pick(2), 2, "reviewer", "Backend Reviewer", "slot-leader-1", ["rust", "sqlcipher"], "Core"),
        makeSlot("slot-reviewer-2", pick(3), 3, "reviewer", "Frontend Reviewer", "slot-leader-1", ["nextjs", "accessibility"], "UI"),
        makeSlot("slot-specialist-1", pick(4), 4, "specialist", "Browser QA Specialist", "slot-leader-1", ["browser_cdp", "visual_qa"], "UI"),
        makeSlot("slot-specialist-2", pick(5), 5, "specialist", "Security Specialist", "slot-leader-2", ["secret_scan", "pentest"], "Security"),
        makeSlot("slot-worker-1", pick(6), 6, "worker", "Hub Rust Worker", "slot-leader-1", ["rust", "sqlite"], "Core"),
        makeSlot("slot-worker-2", pick(7), 7, "worker", "UI Component Worker", "slot-leader-1", ["react", "css"], "UI"),
      ],
    };
  }

  if (preset === "custom") {
    return {
      id: "preset-custom",
      name: "Custom Hierarchy",
      initials: "CH",
      presetOrigin: "custom",
      nameSet: "custom",
      reviewerDefaultTier: "leader",
      allowHumanReviewerOverride: true,
      rejectionLoopThreshold: 3,
      tiers,
      agents: [
        makeSlot("slot-leader-1", "Atlas", 0, "leader", "Primary Leader", "human", ["architecture", "review", "canvas_sync"]),
      ],
    };
  }

  // Default: standard
  return {
    id: "preset-standard",
    name: "Standard Engineering",
    initials: "ST",
    presetOrigin: "standard",
    nameSet,
    reviewerDefaultTier: "leader",
    allowHumanReviewerOverride: true,
    rejectionLoopThreshold: 3,
    tiers,
    agents: [
      makeSlot("slot-leader-1", pick(0), 0, "leader", "Tech Lead", "human", ["architecture", "review", "canvas_sync"]),
      makeSlot("slot-reviewer-1", pick(1), 1, "reviewer", "Code Reviewer", "slot-leader-1", ["review", "evidence"]),
      makeSlot("slot-specialist-1", pick(2), 2, "specialist", "QA & Browser Specialist", "slot-leader-1", ["browser_cdp", "testing"]),
      makeSlot("slot-worker-1", pick(3), 3, "worker", "Frontend Worker", "slot-leader-1", ["nextjs", "react", "css"]),
      makeSlot("slot-worker-2", pick(4), 4, "worker", "Backend Worker", "slot-leader-1", ["rust", "sqlite"]),
      makeSlot("slot-worker-3", pick(5), 5, "worker", "Tests & Docs Worker", "slot-leader-1", ["vitest", "docs"]),
    ],
  };
}

export function applyNameSet(profile: HierarchyProfile, nameSet: AgentNameSetId): HierarchyProfile {
  if (nameSet === "custom") {
    return { ...profile, nameSet };
  }
  const pool = PRESET_AGENT_NAMES[nameSet];
  return {
    ...profile,
    nameSet,
    agents: profile.agents.map((agent, index) => {
      const name = pool[index % pool.length];
      return {
        ...agent,
        name,
        handle: slugifyHandle(name),
      };
    }),
  };
}

/**
 * Protects sole authority: prevents removing or disabling the last active Leader
 * (or last eligible Reviewer when reviewerDefaultTier is not "human").
 */
export function canRemoveOrDisableAgent(
  profile: HierarchyProfile,
  agentId: string,
): { allowed: true } | { allowed: false; reason: string } {
  const target = profile.agents.find((a) => a.id === agentId);
  if (!target || !target.enabled) return { allowed: true };

  if (target.tier === "leader") {
    const remainingLeaders = profile.agents.filter(
      (a) => a.id !== agentId && a.enabled && a.tier === "leader",
    );
    if (remainingLeaders.length === 0) {
      return {
        allowed: false,
        reason: "Protected: at least one active Leader is required in the chain of command.",
      };
    }
  }

  if (profile.reviewerDefaultTier !== "human") {
    const isReviewer = (a: HierarchyAgentSlot) =>
      a.enabled && (profile.tiers[a.tier].permissions.canApproveReview || Boolean(a.canReviewOverride));
    if (isReviewer(target)) {
      const remainingReviewers = profile.agents.filter((a) => a.id !== agentId && isReviewer(a));
      if (remainingReviewers.length === 0) {
        return {
          allowed: false,
          reason: "Protected: switch Reviewer policy to Human or add another Reviewer first.",
        };
      }
    }
  }

  return { allowed: true };
}

/** Ensures reporting lines stay strictly acyclic and respect rank ordering. */
export function validReportingParents(
  profile: HierarchyProfile,
  slotId: string,
  tier: CoreTier,
): { id: string | "human"; label: string }[] {
  const options: { id: string | "human"; label: string }[] = [
    { id: "human", label: "Level 0 · Human Sovereign" },
  ];
  const myRank = TIER_RANK[tier];
  for (const candidate of profile.agents) {
    if (candidate.id === slotId) continue;
    if (TIER_RANK[candidate.tier] < myRank) {
      options.push({
        id: candidate.id,
        label: `${candidate.name} (${TIER_LABEL[candidate.tier]})`,
      });
    }
  }
  return options;
}

export function addAgentSlot(
  profile: HierarchyProfile,
  input: {
    name: string;
    tier: CoreTier;
    roleTitle?: string;
    reportsToId?: string | "human";
    color?: string;
    providerId?: string;
    modelId?: string;
    instructions?: string;
    capabilities?: string[];
  },
): HierarchyProfile {
  const cleanName = input.name.trim().slice(0, 40);
  if (!cleanName) return profile;
  const slug = cleanName.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "agent";
  const existingIds = new Set(profile.agents.map((a) => a.id));
  let id = `slot-${input.tier}-${slug}`;
  let suffix = 2;
  while (existingIds.has(id)) id = `slot-${input.tier}-${slug}-${suffix++}`;

  const defaultParent =
    input.tier === "leader"
      ? "human"
      : profile.agents.find((a) => a.tier === "leader" && a.enabled)?.id ?? "human";
  const color =
    input.color && /^#[0-9a-f]{6}$/i.test(input.color.trim())
      ? input.color.trim().toUpperCase()
      : AGENT_COLOR_PALETTE[profile.agents.length % AGENT_COLOR_PALETTE.length];

  const slot: HierarchyAgentSlot = {
    id,
    name: cleanName,
    handle: slugifyHandle(cleanName),
    color,
    tier: input.tier,
    roleTitle: input.roleTitle?.trim() || `${TIER_LABEL[input.tier]} Agent`,
    reportsToId: input.reportsToId ?? defaultParent,
    providerId: input.providerId?.trim() || undefined,
    modelId: input.modelId?.trim() || undefined,
    instructions: input.instructions?.trim() || undefined,
    capabilities: (input.capabilities ?? []).map((c) => c.trim()).filter(Boolean),
    skillSlugs: [],
    maxConcurrentTasks: input.tier === "worker" ? 1 : 2,
    enabled: true,
  };

  return {
    ...profile,
    agents: [...profile.agents, slot],
  };
}

export function updateAgentSlot(
  profile: HierarchyProfile,
  slotId: string,
  patch: Partial<Omit<HierarchyAgentSlot, "id">>,
): HierarchyProfile {
  return {
    ...profile,
    agents: profile.agents.map((slot) => {
      if (slot.id !== slotId) return slot;
      const nextName = patch.name !== undefined ? patch.name.trim().slice(0, 40) || slot.name : slot.name;
      const nextTier = patch.tier ?? slot.tier;
      let nextReportsTo = patch.reportsToId ?? slot.reportsToId;
      const allowedParents = validReportingParents(profile, slotId, nextTier);
      if (!allowedParents.some((p) => p.id === nextReportsTo)) {
        nextReportsTo = allowedParents[allowedParents.length - 1]?.id ?? "human";
      }
      return {
        ...slot,
        ...patch,
        name: nextName,
        handle: patch.handle?.trim() || slugifyHandle(nextName),
        tier: nextTier,
        reportsToId: nextReportsTo,
      };
    }),
  };
}

export function removeAgentSlot(profile: HierarchyProfile, slotId: string): HierarchyProfile {
  if (!canRemoveOrDisableAgent(profile, slotId).allowed) return profile;
  const fallbackLeader =
    profile.agents.find((a) => a.id !== slotId && a.tier === "leader" && a.enabled)?.id ?? "human";
  return {
    ...profile,
    agents: profile.agents
      .filter((a) => a.id !== slotId)
      .map((a) => (a.reportsToId === slotId ? { ...a, reportsToId: fallbackLeader } : a)),
  };
}

export function countEligibleReviewers(profile: HierarchyProfile): number {
  return profile.agents.filter(
    (a) => a.enabled && (profile.tiers[a.tier].permissions.canApproveReview || Boolean(a.canReviewOverride)),
  ).length;
}

export function parseHierarchyProfile(raw: unknown): HierarchyProfile {
  const fallback = createPresetProfile("standard");
  if (!raw || typeof raw !== "object") return fallback;
  const candidate = raw as Partial<HierarchyProfile>;
  if (typeof candidate.name !== "string" || !Array.isArray(candidate.agents) || candidate.agents.length === 0) {
    return fallback;
  }
  const baseTiers = defaultTiers();
  const tiers: Record<CoreTier, HierarchyTierPolicy> = {
    leader: {
      ...baseTiers.leader,
      ...(candidate.tiers?.leader ?? {}),
      permissions: { ...baseTiers.leader.permissions, ...(candidate.tiers?.leader?.permissions ?? {}) },
    },
    reviewer: {
      ...baseTiers.reviewer,
      ...(candidate.tiers?.reviewer ?? {}),
      permissions: { ...baseTiers.reviewer.permissions, ...(candidate.tiers?.reviewer?.permissions ?? {}) },
    },
    specialist: {
      ...baseTiers.specialist,
      ...(candidate.tiers?.specialist ?? {}),
      permissions: { ...baseTiers.specialist.permissions, ...(candidate.tiers?.specialist?.permissions ?? {}) },
    },
    worker: {
      ...baseTiers.worker,
      ...(candidate.tiers?.worker ?? {}),
      permissions: { ...baseTiers.worker.permissions, ...(candidate.tiers?.worker?.permissions ?? {}) },
    },
  };

  const agents = candidate.agents
    .filter((a): a is HierarchyAgentSlot => Boolean(a && typeof a.id === "string" && typeof a.name === "string"))
    .map((a, idx) => ({
      id: a.id,
      name: a.name.trim().slice(0, 40) || `Agent ${idx + 1}`,
      handle: typeof a.handle === "string" && a.handle.trim() ? a.handle.trim() : slugifyHandle(a.name),
      color: typeof a.color === "string" && /^#[0-9a-f]{6}$/i.test(a.color) ? a.color.toUpperCase() : AGENT_COLOR_PALETTE[idx % AGENT_COLOR_PALETTE.length],
      tier: CORE_TIERS.includes(a.tier) ? a.tier : "worker",
      roleTitle: typeof a.roleTitle === "string" && a.roleTitle.trim() ? a.roleTitle.trim() : "Agent",
      squad: typeof a.squad === "string" && a.squad.trim() ? a.squad.trim() : undefined,
      reportsToId: typeof a.reportsToId === "string" && a.reportsToId.trim() ? a.reportsToId : "human",
      providerId: typeof a.providerId === "string" && a.providerId.trim() ? a.providerId.trim() : undefined,
      modelId: typeof a.modelId === "string" && a.modelId.trim() ? a.modelId.trim() : undefined,
      instructions: typeof a.instructions === "string" && a.instructions.trim() ? a.instructions.trim() : undefined,
      capabilities: Array.isArray(a.capabilities) ? a.capabilities.filter((c): c is string => typeof c === "string") : [],
      skillSlugs: Array.isArray(a.skillSlugs) ? a.skillSlugs.filter((s): s is string => typeof s === "string") : [],
      maxConcurrentTasks: typeof a.maxConcurrentTasks === "number" && a.maxConcurrentTasks >= 1 ? Math.floor(a.maxConcurrentTasks) : 1,
      canReviewOverride: Boolean(a.canReviewOverride),
      enabled: a.enabled !== false,
    }));

  if (agents.length === 0) return fallback;

  return {
    id: typeof candidate.id === "string" && candidate.id ? candidate.id : fallback.id,
    name: candidate.name.trim() || fallback.name,
    initials: typeof candidate.initials === "string" && candidate.initials ? candidate.initials : deriveInitials(candidate.name),
    presetOrigin:
      candidate.presetOrigin === "solo-fast" ||
      candidate.presetOrigin === "standard" ||
      candidate.presetOrigin === "enterprise" ||
      candidate.presetOrigin === "custom"
        ? candidate.presetOrigin
        : "custom",
    nameSet: AGENT_NAME_SETS.some((s) => s.value === candidate.nameSet)
      ? (candidate.nameSet as AgentNameSetId)
      : "default",
    reviewerDefaultTier:
      candidate.reviewerDefaultTier === "human" || CORE_TIERS.includes(candidate.reviewerDefaultTier as CoreTier)
        ? (candidate.reviewerDefaultTier as CoreTier | "human")
        : "leader",
    allowHumanReviewerOverride: candidate.allowHumanReviewerOverride !== false,
    rejectionLoopThreshold:
      typeof candidate.rejectionLoopThreshold === "number" && candidate.rejectionLoopThreshold >= 1
        ? Math.floor(candidate.rejectionLoopThreshold)
        : 3,
    tiers,
    agents,
  };
}
