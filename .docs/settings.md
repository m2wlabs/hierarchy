# Hierarchy Settings

> Draft v0.2 for review. Source reference: Hermes Agent Desktop settings (see links in section 1).
> This file lists the settings items for the Hierarchy Settings modal before we build it in Aurer.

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

## 2. What we keep, replace, or drop

The reference list has 20 settings items. For Hierarchy we keep 13 (some adapted), replace 2, and drop 5.

| Settings item | Decision | Hierarchy item | Reason |
| :--- | :--- | :--- | :--- |
| Model | Keep | Model | Core. Sub-items adapt to Hierarchy tiers. |
| Chat | Keep | Chat | Group Chat is a core screen. |
| Appearance | Keep | Appearance | Replace Pet with Canvas. |
| Workspace | Keep | Workspace | Adapt to local projects, Git worktrees, and indexing. |
| Safety | Keep | Safety | Adapt to agent guardrails and trust. |
| Browser | Drop | — | Hierarchy has no embedded browser. Agent browser checks are skills, not settings. |
| Passwords & Logins | Replace | Access & Security | Hierarchy has no browser password vault. It needs app lock, RBAC, SSO, and encryption. Provider sign-ins stay in Providers. |
| Memory & Context | Keep | Memory & Context | Core. Add Promotion and Embeddings. |
| Voice | Drop | — | No voice features in the Hierarchy spec. |
| Advanced | Keep | Advanced | Add Local Hub, data folder, and logs. |
| Notifications | Keep | Notifications | None. |
| Billing | Replace | Usage & Budgets | No cloud billing. Hierarchy needs local token and cost limits. |
| Providers | Keep | Providers | Providers are interchangeable in Hierarchy. |
| Gateways | Drop | — | No remote gateways. Local Hub settings go in Advanced. |
| Web access | Drop | — | No web app or phone access in the Hierarchy spec. |
| Keyboard Shortcuts | Keep | Keyboard Shortcuts | Command palette is a core feature. |
| Tools & Keys | Keep, adapt | Tools & Keys | Adapt to the MCP server, agent tokens, and tool keys. |
| Sessions | Keep, adapt | Sessions | Adapt to active agents, leases, and history. |
| Plugins | Drop | — | Plugin marketplaces are out of scope in the Hierarchy spec. |
| About | Keep | About | None. |

## 3. Hierarchy settings items (draft)

15 main items. Each sub-item is a page or tab under its main item, like Hermes.

### 1. Model
Default models, tier routing, and delegation.

- **Main model** — Default provider, model, reasoning effort, and context-window override for new projects.
- **Tier models** — Default model for Leader, Reviewer, Specialist, and Worker. Sets cost-aware routing and the minimum trust level per tier.
- **Fallback models** — Backup provider:model routes when the first route fails or is rate-limited.
- **Auxiliary models** — Small, fast models for titling, summaries, compression, and memory extraction. Each task has its own reasoning effort.
- **Delegation** — Worker route, turn limit, parallel worker limit, timeout, and reasoning effort.

### 2. Chat
How the Group Chat behaves and handles attachments.

- **Behavior** — Agent reply style, timezone, reasoning blocks, streaming, typing indicators, and agent-to-agent message display.
- **Attachments** — How image and file attachments reach agents (native vision or text extraction), size limits, and allowed types.

### 3. Appearance
Look and feel, plus System Canvas display.

- **General** — Interface mode (Standard or Simple), sidebar style, density, and reduced motion.
- **Theme** — Light, dark, or system. Accent color and color mode for the System Canvas.
- **Typography** — UI font, chat font, code/log font, and zoom scale.
- **Window & layout** — Sidebar side, pane sizes, reopen last session on launch, and minimize to tray.
- **Chat display** — Transcript width, tool-call rows, inline diffs, and timestamps.
- **Canvas** — Grid, edge style, node labels, and Blueprint vs Live overlay contrast. Replaces the Hermes "Pet" page.

### 4. Workspace
Local projects, Git worktrees, and file access.

- **Projects & discovery** — Default workspace folder, automatic repository discovery, discovery roots, and excluded paths.
- **Git & worktrees** — Base branch, branch prefix (`hierarchy/task-<id>`), worktree folder, and auto-cleanup after merge.
- **Shell environment** — Default working directory, persistent shell, and environment variables passed to agent commands.
- **Files & execution** — Code execution scope, file read limit, and ignored folders (`node_modules`, `.git`, `dist`).

### 5. Safety
Guardrails for agent actions and trust.

- **Approvals** — Approval mode for risky tool calls (smart, manual, off), approval timeout, command allowlist, and emergency stop (pause all agents, lock workspace).
- **Tool access** — Globally enabled tools, default tool permissions, capability probe timeout and retries, and trust states (unverified, verified, restricted, revoked).
- **Boundaries** — Protected paths. Block reads and writes outside the workspace and inside Hierarchy data.
- **Privacy & network** — Secret redaction, private URL access, offline mode, and allowed hosts.
- **Checkpoints** — Rollback snapshots before file edits and the snapshot limit.

### 6. Access & Security
Human access, roles, and encryption. Replaces the Hermes "Passwords & Logins" item.

- **App lock** — Require unlock at launch and after idle time. Uses the OS keychain or biometrics.
- **Members & roles** — Local accounts and RBAC roles: owner, admin, lead, worker, reviewer, auditor, observer.
- **Single sign-on** — OIDC or SAML provider for enterprise workspaces.
- **Encryption** — Evidence vault encryption at rest, key status, and key rotation.

### 7. Memory & Context
Shared memory, context limits, and promotion.

- **Persistent memory** — Shared memory on/off, auto-extract lessons after approval, memory budget (character or token limit), and the user profile.
- **Context & compression** — Context engine, auto-compression, compression threshold, target ratio, protected recent messages, and pre-task memory query limit.
- **Promotion** — Thresholds to promote memory from Project to Workspace to Global (reuse count, upvotes, human approval).
- **Embeddings** — Local or provider embedding model, similarity threshold, and index rebuild.

### 8. Advanced
Hub, runtime limits, data, and logs.

- **Desktop & startup** — Start on login, keep computer awake for long runs, and quick-entry hotkey.
- **Agent limits** — Max agent steps, API retries, turn timeout, and max concurrent agent sessions.
- **Output limits** — Tool output byte limit, file page limit, and line length limit.
- **Local Hub** — Hub port, auto-start with the app, status, and restart.
- **Data & storage** — Data folder, backup, restore, and integrity check.
- **Logs & diagnostics** — Log level, open log folder, and export a diagnostic bundle.

### 9. Notifications
Desktop alerts and sounds.

- **Desktop alerts** — Pick events: approval needed, review requested, task blocked, hook fired, cost limit reached, project complete. Quiet hours.
- **Sounds** — Alert sounds on or off and sound choice.

### 10. Usage & Budgets
Local token and cost control. Replaces the Hermes "Billing" item.

- **Overview** — Local token and cost usage by project, provider, and model. Export or clear the log.
- **Budgets** — Default caps per task, stage, and project (tokens and cost), warning threshold (default 80%), and over-limit action (pause task, pause project, or notify).
- **Price table** — Rates per model for cost estimates, with provider overrides.

### 11. Providers
Connections and credentials for model providers.

- **Accounts** — OAuth or subscription sign-in per provider (Anthropic, OpenAI, Google, OpenRouter, and others).
- **API keys** — Add, test, rotate, and remove keys. Keys stay in the OS keychain.
- **Custom endpoints** — OpenAI-compatible or Anthropic-compatible endpoints: base URL, API mode, proxy, and headers.
- **Local models** — Ollama, LM Studio, and on-device runners: install, discover, and manage local models.

### 12. Keyboard Shortcuts
Keyboard-first navigation and actions.

- **Key bindings** — Rebindable shortcuts for the command palette, session and project navigation, view toggles, and canvas actions. Flags duplicate assignments. Reset to defaults.

### 13. Tools & Keys
The MCP connection for agents and the keys that unlock tools.

- **MCP server** — Enable the server, pick transports (stdio, SSE, HTTP), port, allowed origins, status, and copy-paste client config.
- **Agent tokens** — Issue, rotate, and revoke access tokens for registered agents.
- **Tool keys** — Credentials for outside tools: Git host tokens, browser test tools, and other keys in the OS keychain.

### 14. Sessions
Live agents, leases, and session history.

- **Archive & retention** — Auto-archive idle chat sessions, history retention period, export, and clear local history.
- **Active agents & leases** — Connected agents, heartbeat, claim lease duration, renewal limit, rejection-loop threshold (default 3), and terminate action.

### 15. About
Version, updates, and removal.

- **Version & updates** — App version, build, update channel (stable or beta), check now, auto-update, licenses, and support links.
- **Uninstall** — Reset preferences, factory reset, or uninstall options. Destructive actions need confirmation.

## 4. Patterns to copy from Hermes

1. **Two-level navigation.** A main item opens its sub-items. Do not put all fields on one page.
2. **Scope selector.** Hermes shows an "Applies to" row on config-backed pages. For Hierarchy, this can select the workspace for workspace-scoped defaults, while display settings stay per computer.
3. **Store settings in three buckets.** Per-computer display preferences, per-workspace config, and secrets in the OS keychain.
4. **Settings search.** The command palette can open any settings item or sub-item.
5. **Reset and config export.** Hermes has "Reset to defaults", "Export config", and "Import config" in Settings.

## 5. Open questions for the next pass

1. **Scope:** Keep the Hermes "Applies to" pattern (workspace selector on config-backed pages), or make the modal global only?
2. **Name:** Keep "Tools & Keys" or rename it to "MCP & Tools"?
3. **Order:** Is the current order (AI setup, surfaces, workspace, governance, operations, app) good, or should it follow the Hermes order with drops removed?
4. **Theme:** Build the modal in the light theme first, or add dark tokens in this pass?
