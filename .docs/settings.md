# Hierarchy Settings

> Draft v0.3. Source references: Hermes Agent Desktop settings (section 1) and the local `aurer-studio` repo (`components/studio/settings/`, `lib/ai/agents.ts`, `server/services/orgs/` — section 2).
> This file defines the settings architecture, items, and the **Hierarchy & Agents** builder for the Hierarchy Settings modal before designing/implementing the remaining settings screens in `Hierarchy.aur` and the desktop app.

## 1. Reference: Hermes Agent settings structure

Hermes Desktop uses a two-level settings modal:

- **Main item:** the left column (for example Model, Chat, Workspace).
- **Sub-item:** the pages under a main item (for example Model → Main model, Fallback models).

Researched from the Hermes Desktop docs and the desktop app source:

- Docs: https://hermes-agent.nousresearch.com/docs/user-guide/desktop
- Nav and sections: `apps/desktop/src/app/settings/index.tsx`, `constants.ts`
- Sub-items: `config-subpages.ts`, `appearance-subpages.ts`, `other-subpages.ts`
- Labels: `apps/desktop/src/i18n/en.ts`

| Settings item | Sub-items in Hermes |
| :--- | :--- |
| Model | Main model, Fallback models, Auxiliary models, Subagents, Mixture of Agents |
| Chat | Behavior, Attachments |
| Appearance | General, Theme, Typography, Window & layout, Chat display, Pet |
| Workspace | Projects & discovery, Shell environment, Files & execution |
| Safety | Approvals, Privacy & network, Checkpoints |
| Browser | Browser profile, Local & private URLs |
| Passwords & Logins | Saved credentials, Password managers |
| Memory & Context | Persistent memory, Context & compression |
| Voice | Voice conversation, Speech to text, Text to speech |
| Advanced | Desktop & startup, Agent limits, Tool access, Terminal backend, Output limits |
| Notifications | Desktop alerts, Sounds |
| Billing | Overview, Plans |
| Providers | Accounts, API keys, Custom Endpoints, Local Models |
| Gateways | Primary gateway, Saved connections, Remote updates |
| Web access | Single page: serve the Hermes web app to other devices |
| Keyboard Shortcuts | Key bindings, HUD gesture, Screen capture |
| Tools & Keys | Tools, Settings, Custom |
| Sessions | Archive & retention, Default project folder |
| Plugins | A page per installed plugin with settings |
| About | Version & updates, Uninstall |

Notes from the Hermes research:

- Config-backed pages (Model, Workspace, Safety, Memory & Context, Voice, Chat, Advanced, Tools & Keys) show an **Applies to** selector when there is more than one profile.
- Display preferences (theme, density, keybinds, layout) are stored once per computer. Config, credentials, and sessions stay per profile.
- The newest build also adds **Usage**, **System**, and **Backup & Transfer**. They are not in the reference list.

## 2. Reference: Aurer Studio settings & roster patterns

Researched directly from the local `aurer-studio` repository (`c:\Users\tedy\Desktop\aurer-studio`):

- Settings shell & grouped navigation: `aurer/components/studio/settings/SettingsPage.tsx`, `SettingsSidebar.tsx`, `SettingsPrimitives.tsx`, `settings.ts`
- Agent identities, name sets & per-agent customization: `aurer/components/studio/settings/personal/AgentNamesCard.tsx`, `AgentsSection.tsx`, `aurer/lib/ai/agents.ts`
- Organization structure, role roster & invariants: `aurer/components/studio/settings/OrganizationSections.tsx`, `aurer/.docs/architecture/accounts.md`, `server/services/orgs/migrations/0001_orgs.sql`, `0002_org_governance_guests_outbox.sql`

Key Aurer patterns we adopt and extend for **creating and structuring a Hierarchy**:

| Aurer Pattern | Where in `aurer-studio` | How Hierarchy Adapts It |
| :--- | :--- | :--- |
| **Grouped sidebar + inverted switcher** | `SettingsSidebar.tsx` (`PERSONAL` / `ORGANIZATION` + top workspace switcher) | Grouped settings nav + top **Hierarchy Profile / Workspace Switcher** (`Solo Fast`, `Standard Engineering`, `Strict Enterprise`, `Custom`). |
| **Preset Agent Name Sets + Custom Pool** | `AgentNamesCard.tsx` + `lib/ai/agents.ts` (`AGENT_NAME_SETS`: Default, Artists, Philosophers, Inventors, Wizards, Scientists, Custom) | Named, memorable agent pools with `"Reset"` and `"Add agent"` so Leaders, Reviewers, Specialists, and Workers have distinct identities across Group Chat, System Canvas badges, and Audit Logs. |
| **Per-Agent Customization Modal** | `AgentNamesCard.tsx` (`name`, `AGENT_COLOR_PALETTE` + hex + `agentColorInk()`, `instructions`, `providerId` / `modelId`) | Extended with **Tier**, **Reports To (parent slot)**, **Authority Permissions**, **Capabilities / `SKILL.md` bundles**, and **Per-agent Limits**. |
| **Provider Table + OAuth / CLI Import / BYOK** | `AgentsSection.tsx` (keychain badge, endpoint presets, OAuth sign-in, CLI session import, API key modal, custom OpenAI/Anthropic/Gemini endpoints) | Powers Hierarchy's `Providers` section (aligned with `blueprint-ai-providers.md`) and feeds the per-tier / per-agent model cascade. |
| **Org Overview KPIs + Role Roster Table** | `OrganizationSections.tsx` (`OrgOverviewSection` 4 KPI tiles, `OrgMembersSection` filter `Tabs` + `Search` + role `Select` + `Manage` modal) | Powers the **Hierarchy Overview & Agent Roster** (KPI tiles for Tiers / Agents / Reviewers / Max Parallel Workers; filterable roster table with tier & trust badges). |
| **Protected-Role Invariants & Audit Hooks** | `settings.ts` (`isProtectedSoleOwner()`, `changeMemberRole()`, `appendAuditEvent()`) | Protects **Level 0 Human Sovereign**, enforces self-review isolation, prevents removing the last active Leader/Reviewer required by a locked policy, and logs every hierarchy edit to the hash-chained `audit_log`. |
| **Web & Image Search + Skill Digests** | `AgentsSection.tsx` (`Web & Image Search` card, `Skills` table with `sha256` digest & toggles) | Powers Hierarchy's **Browser & Search** settings (`blueprint-in-app-browser.md`) and **Skill Bundles (`SKILL.md`)** integrity toggles. |

## 3. What we keep, replace, or drop (Hermes + Aurer synthesis)

Starting from the 20 Hermes reference items plus Aurer's roster/org model, Hierarchy defines **18 main items** (adding **Hierarchy** as a first-class top-level item, keeping **Browser** for the in-app CDP browser blueprint, and keeping **Plugins & Skills** for MCP integrations and `SKILL.md` bundles).

| Settings item | Decision | Hierarchy item | Reason |
| :--- | :--- | :--- | :--- |
| *(New — core)* | **Add** | **Hierarchy** | **Core product feature.** Create, customize, and structure agent tiers, reporting lines, reviewer policies, and named agent rosters (inspired by Aurer's `AgentNamesCard` + `OrganizationSections`). |
| Model | Keep | Model | Core. Default models, tier routing defaults, fallbacks, auxiliary models, and delegation. |
| Chat | Keep | Chat | Group Chat is a core screen. |
| Appearance | Keep | Appearance | Replace Pet with System Canvas display & Dark Blueprint toggle. |
| Workspace | Keep | Workspace | Adapt to local projects, Git worktrees, and indexing. |
| Safety | Keep | Safety | Adapt to agent guardrails, capability trust states, and protected boundaries. |
| Browser | Keep, adapt | Browser | Updated from v0.2: Hierarchy now includes an isolated in-app CDP browser (`blueprint-in-app-browser.md`) and read-only web/image search (inspired by Aurer's `AgentsSection`). |
| Passwords & Logins | Replace | Access & Security | Hierarchy needs app lock, human RBAC, SSO, and SQLCipher vault encryption. Provider sign-ins stay in Providers. |
| Memory & Context | Keep | Memory & Context | Core. Add Promotion and Embeddings. |
| Voice | Drop | — | No voice features in the Hierarchy spec. |
| Advanced | Keep | Advanced | Add Local Hub, data folder, and logs. |
| Notifications | Keep | Notifications | Desktop alerts & quiet hours for approvals, drift blocks, and budget caps. |
| Billing | Replace | Usage & Budgets | No cloud billing. Hierarchy needs local token and cost limits. |
| Providers | Keep | Providers | Multi-provider OAuth, CLI import, API keys, custom endpoints, and local models (`blueprint-ai-providers.md` + Aurer `AgentsSection`). |
| Gateways | Drop | — | No remote gateways. Local Hub settings go in Advanced. |
| Web access | Drop | — | No web app or phone access in the Hierarchy spec. |
| Keyboard Shortcuts | Keep | Keyboard Shortcuts | Command palette and canvas navigation shortcuts. |
| Tools & Keys | Keep, adapt | Tools & Keys | Adapt to the loopback MCP server, agent tokens, skill digests, and external tool keys. |
| Sessions | Keep, adapt | Sessions | Adapt to active agents, leases, and history. |
| Plugins | Keep, adapt | Plugins | Updated from v0.2: manages local MCP servers, built-in/external `SKILL.md` bundles, and the right-sidebar Plugins view. |
| About | Keep | About | Version, updates, and factory reset. |

## 4. Hierarchy settings items (draft)

18 main items, organized into 4 sidebar groups (inspired by Aurer's grouped `SettingsSidebar` + top **Hierarchy Profile / Workspace Switcher**):
- **COMMAND & AI:** Hierarchy, Model, Providers, Memory & Context, Chat
- **SURFACE & WORKSPACE:** Appearance, Workspace, Browser, Plugins, Keyboard Shortcuts
- **GOVERNANCE & SECURITY:** Safety, Access & Security, Tools & Keys, Usage & Budgets
- **RUNTIME & APP:** Sessions, Notifications, Advanced, About

### 1. Hierarchy *(New — Aurer-Inspired Builder)*
Create, customize, and structure the agent chain of command, named agent roster, reporting tree, and review/escalation rules. See **Section 5** for the full interactive specification, UI layout, invariants, and data model.

- **Overview & Presets** — Active Hierarchy profile banner, 4 KPI tiles (`Tiers`, `Agents`, `Reviewers`, `Max Parallel`), create/clone/switch/export/import Hierarchy templates (`Solo Fast`, `Standard Engineering`, `Strict Enterprise`, `Custom`), and workspace/project scope selector (`Applies to`).
- **Structure & Chain of Command** — Visual tier & reporting tree builder anchored at immutable Level 0 (`Human Sovereign`). Create, rename, reorder, or nest roles under the 4 core tiers (`Leader`, `Reviewer`, `Specialist`, `Worker`), set `reports_to` / `delegates_to` / `escalates_to` links, and toggle per-tier governance permissions (`can_decompose_spec`, `can_approve_review`, `can_sync_live_map`, `can_propose_change_order`, `can_tag_agents`).
- **Agent Roster & Identities** — Inspired by Aurer's `AgentNamesCard.tsx` and `OrgMembersSection`: choose a preset name set (`Default`, `Artists`, `Philosophers`, `Inventors`, `Wizards`, `Scientists`, `Custom Names`), filter/search configured agent slots by tier or status, add custom agents, and open the **Customize Agent** modal (name, `@handle`, 16-color palette + custom hex, assigned tier & manager, persona instructions layered onto global/tier prompts, provider/model override, `SKILL.md` capabilities, and concurrency/budget caps).
- **Review & Escalation Policies** — Configure who reviews whom (default: `Leader` tier handles reviews; human can override per tier, stage, or project), enforce mandatory self-review isolation, configure rejection-loop escalation path (`Worker → Reviewer → Leader → Human Sovereign` after `N` rejections, default `3`), and set external MCP client default tier assignment.

### 2. Model
Default models, tier routing, and delegation.

- **Main model** — Default provider, model, reasoning effort, and context-window override for new projects.
- **Tier models** — Default provider & model for Leader, Reviewer, Specialist, and Worker (inherited by all agent slots in that tier unless overridden in **Hierarchy → Agent Roster**). Sets cost-aware routing and the minimum trust level per tier.
- **Fallback models** — Backup `provider:model` routes when the first route fails or is rate-limited.
- **Auxiliary models** — Small, fast models for titling, summaries, compression, and memory extraction. Each task has its own reasoning effort.
- **Delegation** — Default worker route, turn limit, parallel worker limit, timeout, and reasoning effort.

### 3. Chat
How the Group Chat behaves and handles attachments.

- **Behavior** — Agent reply style, timezone, reasoning blocks, streaming, typing indicators, and agent-to-agent `@mention` message display.
- **Attachments** — How image and file attachments reach agents (native vision or text extraction), size limits, and allowed types.

### 4. Appearance
Look and feel, plus System Canvas display.

- **General** — Interface mode (Standard or Simple), sidebar style, density, and reduced motion.
- **Theme** — Light, dark, or system. Accent color and Light/Dark Blueprint toggle for the System Canvas.
- **Typography** — UI font, chat font, code/log font, and zoom scale.
- **Window & layout** — Sidebar side, pane sizes, reopen last session on launch, and minimize to tray.
- **Chat display** — Transcript width, tool-call rows, inline diffs, and timestamps.
- **Canvas** — Grid visibility, strictly 90° curved-bend edge radius, node label density (`Z0`–`Z3`), flat `$border-thin`/`$border-thick` border preference, and Blueprint vs Live overlay contrast.

### 5. Workspace
Local projects, Git worktrees, and file access.

- **Projects & discovery** — Default workspace folder, automatic repository discovery, discovery roots, and excluded paths.
- **Git & worktrees** — Base branch, branch prefix (`hierarchy/task-<id>`), worktree folder, and auto-cleanup after merge.
- **Shell environment** — Default working directory, persistent shell, and environment variables passed to agent commands.
- **Files & execution** — Code execution scope, file read limit, and ignored folders (`node_modules`, `.git`, `dist`).

### 6. Browser
Isolated in-app CDP browser and read-only web/image search (`blueprint-in-app-browser.md` + Aurer `AgentsSection`).

- **In-app browser & CDP** — Enable/disable agent browser control, isolated browser profile, headless vs visible watch pane, navigation domain allowlist/denylist, and local dev URL access (`localhost` / `127.0.0.1`).
- **Web & image search** — Enable read-only search for agents, share with external MCP clients, default web search engine (`Auto: DuckDuckGo → Bing → Brave`, or specific engine), and default image source (`Auto`, `Unsplash`, `Pexels`, `Pixabay`, `Openverse`).

### 7. Safety
Guardrails for agent actions and trust.

- **Approvals** — Approval mode for risky tool calls (smart, manual, off), approval timeout, command allowlist, and emergency stop (pause all agents, lock workspace).
- **Tool access** — Globally enabled tools, default tool permissions, capability probe timeout and retries, and trust states (`unverified`, `verified`, `restricted`, `revoked`).
- **Boundaries** — Protected paths. Block reads and writes outside the workspace and inside Hierarchy data.
- **Privacy & network** — Secret redaction, private URL access, offline mode, and allowed hosts.
- **Checkpoints** — Rollback snapshots before file edits and the snapshot limit.

### 8. Access & Security
Human access, roles, and encryption. Replaces the Hermes "Passwords & Logins" item.

- **App lock** — Require unlock at launch and after idle time. Uses the OS keychain or biometrics.
- **Members & roles** — Local accounts and human RBAC roles: `owner`, `admin`, `lead`, `worker`, `reviewer`, `auditor`, `observer` (with Aurer-style sole-owner protection).
- **Single sign-on** — OIDC or SAML provider for enterprise workspaces.
- **Encryption** — SQLCipher / evidence vault encryption at rest, key status, and key rotation.

### 9. Memory & Context
Shared memory, context limits, and promotion.

- **Persistent memory** — Shared memory on/off, auto-extract lessons after approval, memory budget (character or token limit), and the user profile.
- **Context & compression** — Context engine, auto-compression, compression threshold, target ratio, protected recent messages, and pre-task memory query limit.
- **Promotion** — Thresholds to promote memory from Project to Workspace to Global (reuse count, upvotes, human approval).
- **Embeddings** — Local or provider embedding model, similarity threshold, and index rebuild.

### 10. Advanced
Hub, runtime limits, data, and logs.

- **Desktop & startup** — Start on login, keep computer awake for long runs, and quick-entry hotkey.
- **Agent limits** — Max agent steps, API retries, turn timeout, and max concurrent agent sessions.
- **Output limits** — Tool output byte limit, file page limit, and line length limit.
- **Local Hub** — Hub port, auto-start with the app, status, and restart.
- **Data & storage** — Data folder, backup, restore, and integrity check.
- **Logs & diagnostics** — Log level, open log folder, and export a diagnostic bundle.

### 11. Notifications
Desktop alerts and sounds.

- **Desktop alerts** — Pick events: approval needed, review requested, task blocked, architecture drift detected, hook fired, cost limit reached, project complete. Quiet hours.
- **Sounds** — Alert sounds on or off and sound choice.

### 12. Usage & Budgets
Local token and cost control. Replaces the Hermes "Billing" item.

- **Overview** — Local token and cost usage by project, tier, agent, provider, and model. Export or clear the log.
- **Budgets** — Default caps per agent, task, stage, and project (tokens and cost), warning threshold (default 80%), and over-limit action (pause task, pause project, or notify).
- **Price table** — Rates per model for cost estimates, with provider overrides.

### 13. Providers
Connections and credentials for model providers (`blueprint-ai-providers.md` + Aurer `AgentsSection`).

- **Connected providers table** — Provider logo, endpoint preset `Select`, connection status badge (`Signed in` / `Key set` / `Local`), and inline actions (`Sign in` OAuth/PKCE/Device Code, `Import CLI session`, `Key / Edit`, `Refresh models`, `Sign out`). All secrets stay in the OS keychain.
- **Custom endpoints** — OpenAI-compatible, Anthropic-compatible, or Gemini-compatible endpoints: name, protocol, base URL, API key, and comma-separated custom model IDs.
- **Local models** — Ollama, LM Studio, and on-device runners: install, discover, and manage local models.

### 14. Keyboard Shortcuts
Keyboard-first navigation and actions.

- **Key bindings** — Rebindable shortcuts for the command palette, session and project navigation, view toggles, and canvas actions. Flags duplicate assignments. Reset to defaults.

### 15. Tools & Keys
The MCP connection for agents, skills, and the keys that unlock tools.

- **MCP server** — Enable the loopback server, pick transports (`stdio`, `SSE`, `HTTP`), port, allowed origins, status, approved clients table (grant scope & assigned default tier), and copy-paste client config.
- **Agent tokens** — Issue, rotate, and revoke scoped access tokens bound to a specific Hierarchy tier/agent slot.
- **Tool keys** — Credentials for outside tools: Git host tokens, external MCP OAuth tokens, and other keys in the OS keychain.

### 16. Plugins & Skills
Local MCP integrations and `SKILL.md` bundles (synced with the right-sidebar `Plugins` view and Aurer's `Skills` table).

- **Built-in & project skills** — Table showing skill name, version, `sha256` digest, tier/capability binding, and active `Switch`.
- **External MCP servers** — Connect/pause/remove external MCP servers and control `"Import skills from external MCP servers"` (digest re-approval toggle inspired by Aurer's `requireSkillDigestReapproval`).

### 17. Sessions
Live agents, leases, and session history.

- **Archive & retention** — Auto-archive idle chat sessions, history retention period, export, and clear local history.
- **Active agents & leases** — Connected agents (with their Hierarchy tier & color badge), heartbeat, claim lease duration, renewal limit, rejection-loop threshold (default 3), and terminate action.

### 18. About
Version, updates, and removal.

- **Version & updates** — App version, build, update channel (stable or beta), check now, auto-update, licenses, and support links.
- **Uninstall** — Reset preferences, factory reset, or uninstall options. Destructive actions need confirmation.

---

## 5. Deep Dive: Creating & Structuring the Hierarchy (Aurer-Inspired Spec)

This section specifies how users create, customize, and structure an agent hierarchy inside **Settings → Hierarchy**, combining Hierarchy's chain-of-command law (`hierarchy.md` §1 & §4) with the exact UI primitives and state invariants proven in `aurer-studio`.

### 5.1 Hierarchy Profiles (Create, Clone, Switch, Scope)
Users rarely want one rigid org chart for every repo. Inspired by Aurer's `workspaces[]` array and inverted `SettingsSidebar` switcher:
- **Built-in Starter Presets** (immutable templates users can clone or activate):
  1. **Solo Fast** — `Human → 1 Leader (also Reviewer) → 2 Workers` (low token overhead for small features).
  2. **Standard Engineering** *(default)* — `Human → 1 Leader → 1 Independent Reviewer + 1 Specialist → 3 Workers`.
  3. **Strict Enterprise** — `Human → 2 Domain Leaders (Architecture, Security) → 2 Independent Reviewers → 2 Specialists (QA/Browser, Perf) → 4 Workers`.
  4. **Custom** — Start blank from immutable Level 0 (`Human Sovereign`) and build your own tiers, squads, and agent roster.
- **Profile Actions:** `New Hierarchy`, `Duplicate`, `Rename`, `Set as Workspace Default`, `Export JSON / Import JSON`, `Reset to Preset`, `Delete` (blocked if currently active on a running stage without reassignment).
- **Applies-to Scope:** A profile can be bound at **Global default**, **Workspace**, or **Project** level. Switching the active profile on an unlocked project takes effect immediately; switching on an **active, locked stage** requires confirmation and logs a `hierarchy.profile_changed` event to the `audit_log`.

### 5.2 Structure & Chain of Command Builder (`Structure` Sub-Page)
A clean visual tree + policy inspector inside the Settings modal (no heavy graph canvas needed inside Settings — structured indented tier tree + crisp detail cards using Hierarchy's kit components):

```text
Level 0: Human Sovereign [Protected · Immutable]
 └── Level 1: Leader Tier (1–2 slots)  · [Decompose] [Review] [Live Map] [Change Order]
      ├── Level 2: Reviewer Tier (1–2 slots) · [Review Gate] [Evidence Verify] [Self-Review Blocked]
      ├── Level 2: Specialist Tier (0–N slots) · [Domain Probes] [Browser / Security]
      └── Level 3: Worker Tier (1–N slots) · [Isolated Worktree] [Implement & Test]
```

What users can create & edit here:
1. **Add / Rename / Reorder Custom Roles or Squads under Any Core Tier:**
   - Every role maps to one of the 4 Hub enforcement ranks (`leader`, `reviewer`, `specialist`, `worker`) so the Rust state machine always knows its exact legal authority, while users can give it domain structure (e.g., `Architecture Lead`, `UI Specialist`, `Rust Worker`, `QA Reviewer`).
   - Optional **Squads / Domains** (e.g. `Frontend Squad`, `Hub/Rust Squad`) let users group Workers + Specialists under a dedicated `Leader` and bind default `path_globs` (linking straight into the System Canvas boxes!).
2. **Reporting & Escalation Tree (`reports_to` / `escalates_to`):**
   - Each role picks its parent node (`Select`: `Human Sovereign` or a higher-rank role/tier).
   - **Acyclic & Rank-Order Guard (Hub-enforced):** A role cannot report to a lower-rank tier or form a cycle; `Human Sovereign` is always the root and cannot be deleted, demoted, or bypassed (same invariant pattern as Aurer's `isProtectedSoleOwner()`).
3. **Per-Tier Capability & Authority Matrix (`Switch` rows):**
   - `Decompose spec & create tasks` (default: Leader only)
   - `Approve / reject review gates` (default: Leader + Reviewer; **human-configurable** per project)
   - `Sync Live Codebase Map & Z3 contracts` (default: Leader only)
   - `Propose Architecture Change Orders` (default: Leader only — Human always approves)
   - `Tag other agents in Group Chat (@mention)` (default: all tiers; optionally restrict Workers to tagging their own Leader/Specialist)
   - `Allow external MCP agents to claim this tier` (default: Worker ON; Leader/Reviewer require explicit scoped token)

### 5.3 Agent Roster & Identity Catalog (`Roster` Sub-Page — Aurer `AgentNamesCard` + `OrgMembersSection`)
Directly adapts Aurer's proven `AgentNamesCard.tsx` (`lib/ai/agents.ts`) and `OrgMembersSection` (`OrganizationSections.tsx`):

1. **Top Summary Strip (4 KPI tiles, matching Aurer's `OrgOverviewSection`):**
   - `Configured Agents` (e.g. `7 active`)
   - `Leaders & Reviewers` (e.g. `2 · isolation ON`)
   - `Max Parallel Workers` (e.g. `4 worktrees`)
   - `Est. Cost Profile` (e.g. `Tier-routed · ~45% saved`)
2. **Agent Name Set Bar (from `AgentNamesCard.tsx`):**
   - Kit `Tabs` for preset identity pools: `Default` (`Phantom`, `Drift`, `Flare`, `Onyx`, `Nova`, `Hex`, `Echo`, `Mirage`), `Artists`, `Philosophers`, `Inventors`, `Wizards`, `Scientists`, and `Custom Names` + `"Reset"` button.
   - Auto-assigns distinct colors from a 16-color palette (`AGENT_COLOR_PALETTE`) with automatic luminance contrast (`agentColorInk()`) for Group Chat pills, Left/Right pane avatars, and System Canvas node badges.
3. **Filterable Agent Roster Table (from `OrgMembersSection`):**
   - Toolbar: Filter `Tabs` (`All`, `Leaders`, `Reviewers`, `Specialists`, `Workers`), `Search` input, Tier/Provider `Select`, and primary `Button` **`+ Add Agent`**.
   - Columns: `Agent` (color dot/avatar + name + `@handle` + persona/override badge), `Tier & Reports To`, `Model Route` (`Inherits Leader` or explicit override badge), `Capabilities & Trust` (`verified` / `unverified`), `Status` (`Active` / `Paused` / `Idle`), `Action` (`Customize` / `Remove`).
4. **Customize / Create Agent Modal (extended from `AgentNamesCard.tsx`):**
   - **Identity:** Name, `@handle`, accent color picker (16 swatches + custom `#RRGGBB` hex input).
   - **Position in Hierarchy:** Core Tier (`Select`: `Leader`, `Reviewer`, `Specialist`, `Worker`), Role Label (e.g. `"Backend Reviewer"`), Squad (optional), Reports To (`Select` higher tier/agent).
   - **Model & Provider Override:** Preferred Provider (`Select`: `"Inherit tier default"` or any connected provider from **Settings → Providers**), Preferred Model (`Select` dynamically populated from that provider's discovered models), optional Reasoning Effort override.
   - **Persona & Instructions:** `TextArea` layered onto `Global instructions → Tier instructions → Project SKILL.md → Agent persona` (`buildAgentInstructions()` pattern from `lib/ai/agents.ts`).
   - **Capabilities & Guardrails:** Attached `SKILL.md` bundles, required capability probes, max concurrent task claims (`1` default for Workers), per-agent token/cost cap, and `Can review tasks` override toggle (still obeys mandatory self-review prohibition!).

### 5.4 Flexible Reviewer & Escalation Rules (`Routing & Review` Sub-Page)
- **Default Reviewer Tier:** `Leader` (locked default from architectural decisions, human-changeable to `Reviewer`, `Leader + Reviewer`, or `Human only`).
- **Per-Task / Per-Stage Human Override:** Toggle allowing the human user to reassign any task's reviewer on the fly from the Review Queue or Task Detail without editing the global hierarchy.
- **Hard Invariants (Never Bypassable by Agents):**
  1. **Zero Self-Review:** Even if a Leader executes a task directly, the Hub blocks them from approving their own work; it routes to another Leader/Reviewer or escalates to the Human Sovereign.
  2. **Sole-Authority Protection:** You cannot delete or pause the last active Leader or last eligible Reviewer in a running hierarchy without reassigning or switching the profile to `Human review`.
  3. **Escalation Chain:** Configurable rejection threshold (default `3`). Sequence: `Worker → Reviewer → Assigned Leader → Human Sovereign`.
  4. **Full Audit Trail:** Every structural mutation (`hierarchy.profile_created`, `hierarchy.tier_updated`, `hierarchy.agent_added`, `hierarchy.agent_customized`, `hierarchy.review_policy_changed`) writes an immutable entry to `audit_log`.

### 5.5 Conceptual Data Model (Adapted from Aurer `lib/ai/agents.ts` & `settings.ts`)

```ts
export type CoreTier = "leader" | "reviewer" | "specialist" | "worker";
export type AgentNameSetId =
  | "default"
  | "artists"
  | "philosophers"
  | "inventors"
  | "wizards"
  | "scientists"
  | "custom";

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
  color: string; // #RRGGBB validated; contrast ink computed via agentColorInk()
  tier: CoreTier;
  roleTitle: string;
  squad?: string;
  reportsToId: string | "human";
  providerId?: string; // undefined => inherit tier default
  modelId?: string;
  instructions?: string; // layered onto global + tier + SKILL.md
  capabilities: string[];
  skillSlugs: string[];
  maxConcurrentTasks: number;
  canReviewOverride?: boolean; // still subject to Hub self-review isolation
  enabled: boolean;
}

export interface HierarchyProfile {
  id: string;
  name: string;
  initials: string;
  presetOrigin: "solo-fast" | "standard" | "enterprise" | "custom";
  scope: "global" | "workspace" | "project";
  nameSet: AgentNameSetId;
  reviewerDefaultTier: CoreTier | "human";
  allowHumanReviewerOverride: boolean;
  rejectionLoopThreshold: number; // default 3
  tiers: Record<CoreTier, HierarchyTierPolicy>;
  agents: HierarchyAgentSlot[];
}
```

### 5.6 Design Notes for `Hierarchy.aur` Settings Pages
When designing the `Settings → Hierarchy` screens in `Hierarchy.aur`:
- Reuse existing kit components strictly (`Tabs`, `Select`, `Button`, `Iconbutton`, `Tag`, `Statusbadge`, `Alert`, `Switch`, `Avatar`, `Search`, `Kpicard`, `Modal`).
- Keep the `30px` top bar (`Settings-modal.content.topbar`) and clean Hierarchy light palette (`$bg`, `$surface`, `$surface-2`, `$ink`, `$brand-ink`, `$brand-sun`, `$border-thin`, zero drop glows).
- Place the inverted **Hierarchy Profile Switcher** at the top of the Settings left sidebar (directly mirroring Aurer's `SettingsSidebar.tsx`), followed by grouped nav headers (`COMMAND & AI`, `SURFACE & WORKSPACE`, `GOVERNANCE & SECURITY`, `RUNTIME & APP`).

---

## 6. Patterns to copy from Hermes & Aurer

1. **Two-level navigation + grouped sidebar.** Main sidebar items grouped cleanly (Aurer `SettingsSidebar.tsx`), opening sub-tabs inside the content pane (Hermes) so no page is overloaded.
2. **Scope & profile switcher.** Top-of-sidebar Hierarchy Profile / Workspace switcher (Aurer) paired with an "Applies to" scope selector on config-backed pages (Hermes), while display preferences stay per computer.
3. **Store settings in three buckets.** Per-computer display preferences, per-workspace/project config (including `HierarchyProfile` stored in SQLCipher), and secrets strictly in the OS keychain.
4. **Live settings search.** Top search bar inside Settings + command palette jumping directly to any settings item, sub-tab, or agent slot (Aurer `searchSettingsSections()`).
5. **Reset, clone, and JSON export/import.** Every Hierarchy profile and agent name set supports `"Reset to defaults"`, `"Duplicate"`, `"Export config"`, and `"Import config"`.

## 7. Open questions for the next pass

1. **Scope:** Should a Project inherit the Workspace's active `HierarchyProfile` by default with an optional per-project override toggle, or pick a profile explicitly in the New Project wizard?
2. **Name:** Keep "Tools & Keys" or rename it to "MCP & Tokens"?
3. **Visual Hierarchy Preview:** Inside `Settings → Hierarchy → Structure`, should the org chart stay a crisp indented tree list (fast to scan & edit) or also include a mini read-only 90° orthogonal org diagram preview?
4. **Theme:** Build the Settings modal pages in the light theme first, or design dark tokens in the same pass?
