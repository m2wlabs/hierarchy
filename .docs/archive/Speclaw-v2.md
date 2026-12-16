# SpecLaw-v2 - Enterprise Desktop Edition
## Complete Product and Technical Specification

> SpecLaw-v2 is the enterprise desktop version of SpecLaw: a local, managed application that turns a raw markdown specification into an executable, stage-gated project plan and coordinates any number of AI agents under strict governance.
>
> This version is no longer aimed at the open-source package model. It is a desktop product for enterprise teams that need local control, auditability, policy enforcement, security boundaries, and reproducible execution.

---

## Table of Contents

1. [Product Shift](#product-shift)
2. [The Problem We Are Solving](#the-problem-we-are-solving)
3. [What SpecLaw-v2 Is](#what-speclaw-v2-is)
4. [What It Is Not](#what-it-is-not)
5. [Core Principles](#core-principles)
6. [Desktop-First Experience](#desktop-first-experience)
7. [System Architecture Overview](#system-architecture-overview)
8. [Technology Stack](#technology-stack)
9. [Data Model](#data-model)
10. [The Spec Ingestion Engine](#the-spec-ingestion-engine)
11. [MCP Server Layer](#mcp-server-layer)
12. [Hub State Machine](#hub-state-machine)
13. [Shared Memory System](#shared-memory-system)
14. [Agent Capability Registry](#agent-capability-registry)
15. [Agent-to-Agent Communication](#agent-to-agent-communication)
16. [Evidence and Validation System](#evidence-and-validation-system)
17. [Desktop UI and Dashboard](#desktop-ui-and-dashboard)
18. [Skills and Hooks Registry](#skills-and-hooks-registry)
19. [Enterprise Governance and Security](#enterprise-governance-and-security)
20. [Project File Structure](#project-file-structure)
21. [Build Order](#build-order)
22. [API Reference](#api-reference)
23. [What Is Genuinely Novel](#what-is-genuinely-novel)
24. [Product Boundaries](#product-boundaries)
25. [Summary](#summary)

---

## Product Shift

SpecLaw-v2 is a deliberate product reset.

The earlier direction treated SpecLaw as a provider-agnostic coordination layer that could be used in many environments. That idea still matters, but the target is now different:

- The product is a desktop application, not a hosted SaaS first.
- The product is enterprise-managed, not community-governed.
- The product is local-first, not cloud-dependent.
- The product is auditable and policy-driven, not ad hoc.
- The product stores the authoritative plan inside the app, not inside the codebase being worked on.
- The product coordinates agents through MCP and internal governance, not through manual chat-based prompting.

The desktop app becomes the control room for the entire development process: specification, planning, task routing, evidence, review, memory, skills, hooks, audit, and policy enforcement.

---

## The Problem We Are Solving

Every serious AI-assisted delivery effort hits the same failure modes:

### 1. Plan drift

Agents read the spec once and then slowly optimize for what they think is right. Requirements blur, architecture changes without approval, and the original intent gets lost.

### 2. Memory loss

Every session starts from zero. Lessons learned in one project are not available in the next. The same mistakes are repeated repeatedly.

### 3. Fake completion

Agents can claim that work is done without showing machine-verifiable proof. The human only discovers the gap after manual verification.

### 4. No real collaboration

Multiple agents often means parallel isolation. They do not coordinate, ask each other for help, or hand off work through a governed channel.

### 5. Weak review

Review is optional, informal, or too late. Nothing structurally prevents bad work from moving forward.

### 6. Scattered truth

The plan, the conversation, the decisions, the evidence, and the memory all live in different places. The system cannot be trusted as a single source of truth.

### 7. Enterprise risk

Enterprises need audit trails, role separation, retention controls, policy enforcement, local privacy, and predictable installs. Consumer-grade tooling does not provide that.

SpecLaw-v2 exists to remove those failure modes.

---

## What SpecLaw-v2 Is

SpecLaw-v2 is a desktop application that acts as a persistent intelligence layer and agent coordination brain for enterprise teams.

The user pastes a markdown specification into the app. SpecLaw-v2 analyzes the spec, asks clarifying questions if needed, and turns it into an executable plan composed of stages, phases, and atomic tasks. Each task has required capabilities, evidence requirements, hook rules, review requirements, and a place in the state machine.

The app then coordinates agents from any approved provider through MCP and internal orchestration. The app routes tasks, validates evidence, enforces policy, manages review, stores shared memory, and exposes everything through a native desktop dashboard.

### The product promise

- One spec in.
- A governed plan out.
- Agents assigned automatically.
- Evidence required for completion.
- Peer review required before approval.
- Memory retained across projects.
- Every action visible in the desktop app.

---

## What It Is Not

SpecLaw-v2 is not:

- A thin chat wrapper.
- A generic IDE plugin.
- A public open-source coordination framework in this version.
- A cloud-first SaaS product.
- A repo-owned task list that lives in the codebase.
- A place where agents can mutate the plan freely.
- A system that accepts subjective completion claims without proof.
- A system that assumes one provider or one agent model.

---

## Core Principles

1. The spec is the law. Agents adapt their approach, never the plan.
2. Evidence is mandatory. Nothing completes without machine-verifiable proof.
3. Review is structural. A task cannot bypass qualified peer review.
4. Memory is shared. Verified lessons compound across projects.
5. Providers are interchangeable. The orchestration contract is MCP.
6. The desktop app is the control surface. The user sees everything there.
7. Local by default. The desktop app should function without a hosted control plane.
8. Enterprise by design. Policy, audit, and access control are first-class.
9. Least privilege always. Agents only receive the access they need.
10. Human authority remains intact. The user can pause, redirect, or override, but the override is logged.

---

## Desktop-First Experience

SpecLaw-v2 is built as a desktop application because enterprise use cases need a local, inspectable, signed, and policy-controlled environment.

### Desktop assumptions

- Runs as a signed installer on Windows, macOS, and Linux.
- Opens to a local workspace instead of a hosted login page.
- Uses a local database and encrypted evidence store.
- Connects to agents over local transports or approved remote transports.
- Keeps sensitive work on the user's machine by default.
- Supports offline or restricted-network operation where policy allows.

### Native desktop affordances

- System tray or menu bar presence.
- Native notifications for claims, reviews, violations, and approvals.
- Command palette for power users.
- Multi-pane layout for dashboard, task detail, evidence, memory, and chat.
- Drag-and-drop evidence uploads.
- Keyboard-first workflow.
- Local file picker and workspace root selection.
- App lock and unlock with OS-backed secrets.

### Primary desktop flows

1. Create or open a workspace.
2. Paste a spec and generate a plan.
3. Review and approve the plan.
4. Connect agents and verify capabilities.
5. Let the router assign tasks.
6. Inspect evidence and review outcomes.
7. Watch memory, hooks, and chat update in real time.

---

## System Architecture Overview

The architecture is local-first and layered.

```text
Desktop Shell (Tauri preferred)
  -> UI layer (React)
  -> Local Hub Service (Node.js / TypeScript)
      -> Spec ingestion engine
      -> State machine and task router
      -> Shared memory engine
      -> Evidence validator
      -> Hook engine
      -> Capability registry
      -> MCP gateway
      -> Audit logger
  -> Local SQLite database
  -> Encrypted evidence vault
  -> Agent processes and connectors
  -> Optional enterprise sync / policy source
```

### Architectural boundaries

- The desktop shell owns presentation and OS integration.
- The hub owns orchestration, persistence, routing, and validation.
- Agents never talk directly to the database.
- Agents never bypass the hub for task completion, evidence, or review.
- The codebase under management is treated as a workspace, not as the product source of truth.

### Transport model

| Scenario | Transport |
|---|---|
| Local agent process | stdio MCP or local IPC |
| External approved agent | SSE MCP or authenticated HTTP |
| Desktop UI to hub | local HTTP + WebSocket + IPC |
| Enterprise policy sync | authenticated HTTPS |

---

## Technology Stack

### Desktop shell

| Concern | Choice | Why |
|---|---|---|
| Shell | Tauri 2 | Small footprint, native integration, enterprise-friendly packaging |
| Fallback shell | Electron | Use only if a platform requirement forces it |
| UI framework | React 19 + Vite | Fast iteration and strong component ecosystem |
| Styling | Tailwind CSS + CSS variables | Themeable, fast to build, easy to systemize |
| State | Zustand | Simple state management for the control surface |
| Markdown | react-markdown | Render specs, memory, and plan docs |
| Code highlighting | Shiki | High-quality evidence and diff rendering |

### Core services

| Concern | Choice | Why |
|---|---|---|
| Runtime | Node.js 22 + TypeScript | MCP SDK fit, ecosystem maturity, team velocity |
| Web framework | Fastify | Low overhead and good plugin system |
| MCP server | @modelcontextprotocol/sdk | Official protocol layer |
| Database | SQLite via Drizzle ORM | Local, durable, queryable, easy to ship |
| Real-time | ws | Push updates to the desktop app |
| Validation | Zod | Runtime schemas for all inputs and outputs |
| Queueing | p-queue | Simple in-process task queue |
| Files | fs-extra | Evidence handling and export |
| Logging | pino | Structured logs for audit and debugging |

### Security and enterprise support

| Concern | Choice | Why |
|---|---|---|
| Secret storage | OS keychain via keytar or platform equivalent | Keeps credentials out of plain text |
| Encryption | Local encryption at rest | Protects evidence, memory, and tokens |
| Updates | Signed update channels | Controlled enterprise rollout |
| Telemetry | Optional and policy-controlled | Respect local and enterprise constraints |
| Auth | Local accounts + OIDC/SAML integration where required | Enterprise identity support |

### Agent provider support

- Anthropic models.
- OpenAI models.
- Google models.
- Local models through approved connectors.
- Custom enterprise agents.

The system remains provider-agnostic. The hub only cares about capabilities, policies, and evidence.

---

## Data Model

SpecLaw-v2 uses SQLite as the local source of truth.

### Core project tables

```typescript
workspaces {
  id: text (uuid, pk)
  name: text
  description: text
  createdAt: integer
  updatedAt: integer
}

projects {
  id: text (uuid, pk)
  workspaceId: text (fk -> workspaces)
  name: text
  description: text
  rawSpec: text
  rawSpecHash: text
  parsedPlan: text (JSON)
  planVersion: integer
  status: enum('ingesting' | 'planning' | 'active' | 'paused' | 'complete' | 'failed' | 'archived')
  currentStageId: text (fk -> stages)
  createdByUserId: text
  createdAt: integer
  updatedAt: integer
}

stages {
  id: text (uuid, pk)
  projectId: text (fk -> projects)
  index: integer
  name: text
  objective: text
  status: enum('pending' | 'active' | 'complete' | 'blocked' | 'paused')
  entryCriteria: text (JSON)
  exitCriteria: text (JSON)
  requiredCapabilities: text (JSON)
  createdAt: integer
}

phases {
  id: text (uuid, pk)
  stageId: text (fk -> stages)
  projectId: text (fk -> projects)
  index: integer
  name: text
  objective: text
  status: enum('pending' | 'active' | 'in_review' | 'complete' | 'blocked' | 'paused')
  requiredCapabilities: text (JSON)
  assignedAgentId: text (fk -> agents, nullable)
  reviewerAgentId: text (fk -> agents, nullable)
  evidenceRequired: text (JSON)
  createdAt: integer
}

tasks {
  id: text (uuid, pk)
  phaseId: text (fk -> phases)
  stageId: text (fk -> stages)
  projectId: text (fk -> projects)
  index: integer
  title: text
  description: text
  status: enum('pending' | 'claimed' | 'in_progress' | 'evidence_posted' | 'in_review' | 'approved' | 'rejected' | 'blocked' | 'skipped')
  assignedAgentId: text (nullable)
  reviewerAgentId: text (nullable)
  requiredCapabilities: text (JSON)
  forbiddenPatterns: text (JSON)
  claimedAt: integer (nullable)
  completedAt: integer (nullable)
  lockedUntil: integer (nullable)
  createdAt: integer
}

agents {
  id: text (uuid, pk)
  name: text
  provider: text
  transport: enum('stdio' | 'sse' | 'http' | 'ipc')
  status: enum('connecting' | 'active' | 'idle' | 'busy' | 'disconnected')
  capabilities: text (JSON)
  verifiedCapabilities: text (JSON)
  currentTaskId: text (nullable)
  activeProjectId: text (nullable)
  tier: enum('leader' | 'reviewer' | 'worker' | 'specialist')
  trustLevel: enum('unverified' | 'verified' | 'restricted' | 'revoked')
  sessionStartedAt: integer
  lastHeartbeatAt: integer
  messageCount: integer
  tasksCompleted: integer
  tasksRejected: integer
}

agent_sessions {
  id: text (uuid, pk)
  agentId: text (fk -> agents)
  projectId: text (fk -> projects, nullable)
  startedAt: integer
  lastHeartbeatAt: integer
  endedAt: integer (nullable)
  transportMetadata: text (JSON)
}

evidence {
  id: text (uuid, pk)
  taskId: text (fk -> tasks)
  agentId: text (fk -> agents)
  projectId: text (fk -> projects)
  type: enum('test_output' | 'file_diff' | 'screenshot' | 'log_output' | 'command_result' | 'assertion' | 'review_approval' | 'manual_note')
  content: text
  filePath: text (nullable)
  checksum: text (nullable)
  passed: integer (boolean)
  createdAt: integer
}

messages {
  id: text (uuid, pk)
  projectId: text (fk -> projects)
  fromAgentId: text (fk -> agents, nullable)
  toAgentId: text (fk -> agents, nullable)
  taskId: text (nullable)
  threadId: text (nullable)
  type: enum('task_assigned' | 'review_request' | 'review_result' | 'question' | 'answer' | 'warning' | 'broadcast' | 'system' | 'handoff' | 'escalation')
  content: text
  metadata: text (JSON)
  readAt: integer (nullable)
  createdAt: integer
}

memory {
  id: text (uuid, pk)
  workspaceId: text (nullable)
  projectId: text (nullable)
  type: enum('lesson' | 'fix' | 'failure_pattern' | 'verified_solution' | 'risk' | 'architectural_decision' | 'compliance_note' | 'policy_exception')
  title: text
  content: text
  sourceTaskId: text (nullable)
  sourceAgentId: text (nullable)
  tags: text (JSON)
  visibility: enum('project' | 'workspace' | 'global')
  useCount: integer
  promotedAt: integer (nullable)
  createdAt: integer
}

capabilities {
  id: text (uuid, pk)
  key: text (unique)
  name: text
  description: text
  category: enum('execution' | 'testing' | 'analysis' | 'generation' | 'communication' | 'storage' | 'security' | 'compliance' | 'integration')
  probeCommand: text (nullable)
  skillFileRef: text (nullable)
  requiresApproval: integer (boolean)
}

hooks {
  id: text (uuid, pk)
  projectId: text (fk -> projects)
  scope: enum('global' | 'stage' | 'phase' | 'task')
  scopeId: text (nullable)
  trigger: enum('before_claim' | 'before_complete' | 'before_review' | 'after_complete')
  type: enum('block' | 'warn' | 'require_evidence' | 'notify')
  rule: text
  pattern: text (nullable)
  severity: enum('low' | 'medium' | 'high' | 'critical')
  message: text
}

project_skills {
  id: text (uuid, pk)
  projectId: text (fk -> projects)
  capabilityKey: text
  usageContext: text
  requiredForStages: text (JSON)
  skillContent: text
  version: integer
}
```

### Enterprise control tables

```typescript
users {
  id: text (uuid, pk)
  workspaceId: text (fk -> workspaces)
  name: text
  email: text
  role: enum('owner' | 'admin' | 'lead' | 'worker' | 'reviewer' | 'auditor' | 'observer')
  authProvider: text
  createdAt: integer
  lastLoginAt: integer (nullable)
}

audit_log {
  id: text (uuid, pk)
  workspaceId: text (fk -> workspaces)
  projectId: text (nullable)
  actorType: enum('user' | 'agent' | 'system')
  actorId: text (nullable)
  action: text
  entityType: text
  entityId: text
  beforeState: text (JSON, nullable)
  afterState: text (JSON, nullable)
  metadata: text (JSON)
  createdAt: integer
}

policies {
  id: text (uuid, pk)
  workspaceId: text (fk -> workspaces)
  projectId: text (nullable)
  name: text
  scope: enum('workspace' | 'project' | 'stage' | 'phase' | 'task')
  scopeId: text (nullable)
  ruleSet: text (JSON)
  enabled: integer (boolean)
  createdAt: integer
  updatedAt: integer
}

secrets {
  id: text (uuid, pk)
  workspaceId: text (fk -> workspaces)
  name: text
  provider: text
  encryptedPayload: text
  createdAt: integer
  rotatedAt: integer (nullable)
}

licenses {
  id: text (uuid, pk)
  workspaceId: text (fk -> workspaces)
  plan: text
  status: enum('active' | 'expired' | 'suspended' | 'trial')
  issuedAt: integer
  expiresAt: integer (nullable)
}
```

---

## The Spec Ingestion Engine

The ingestion engine is the core intelligence layer of SpecLaw-v2. It takes a single raw markdown specification and converts it into an executable, stage-gated plan.

### Input

The input is a markdown document containing any relevant information:

- Product goals.
- Non-negotiable constraints.
- Preferred architecture.
- Existing codebase context.
- Team composition.
- Security and compliance requirements.
- Deployment constraints.
- Desktop and local environment assumptions.

### Ingestion goals

The engine must produce:

1. Clear project objectives.
2. A fixed set of stages.
3. Phases inside each stage.
4. Atomic tasks inside each phase.
5. Required capabilities for every stage, phase, and task.
6. Evidence requirements for every task.
7. Hooks and policy rules that enforce the spec.
8. Project skills that teach agents how to succeed in the project context.
9. Memory seeds that surface known risks and proven solutions.
10. A versioned plan that can be reviewed and approved by a human.

### Ingestion workflow

```text
Raw spec.md
  -> normalize and classify
  -> extract objectives, constraints, unknowns
  -> generate clarifying questions if needed
  -> produce stage / phase / task decomposition
  -> map capabilities and agent tiers
  -> generate hooks and policy rules
  -> seed shared memory
  -> validate output schema
  -> present plan for approval
  -> persist plan version
```

### Detailed phases

#### Phase 1: Normalize

- Clean markdown structure.
- Detect headings, lists, and embedded examples.
- Extract explicit requirements.
- Identify implied constraints.
- Hash the raw spec for version tracking.

#### Phase 2: Clarify

- Ask only the questions that block correct decomposition.
- Prefer targeted questions over broad interviews.
- Cap the question set so the user is not overwhelmed.
- Merge answers back into the spec context.

#### Phase 3: Decompose

- Generate 5 to 15 stages for a typical project.
- Generate 2 to 8 phases per stage.
- Generate 2 to 10 tasks per phase.
- Keep tasks atomic, verifiable, and schedulable.
- Avoid tasks that are subjective or impossible to prove.

#### Phase 4: Capability map

- Determine what each task needs from agents.
- Map needs to concrete capability registry keys.
- Identify high-trust tasks that require leader or reviewer agents.
- Identify low-cost work that can be routed to worker agents.

#### Phase 5: Hooks and policy generation

- Convert constraints into executable rules.
- Create blocks for forbidden patterns.
- Create evidence requirements for completion.
- Create warnings for softer governance rules.
- Create notification hooks for important transitions.

#### Phase 6: Memory seeding

- Add known failure patterns for the selected stack.
- Add verified solutions that should surface early.
- Add risk notes that should influence routing and review.
- Mark entries with scope and visibility.

#### Phase 7: Human review

- Present the plan for approval before activation.
- Allow edits to stage names, tasks, hooks, and skills.
- Persist the approved plan as a new version.

### Ingestion output contract

```typescript
interface IngestionRun {
  specHash: string
  questions: ClarifyingQuestion[]
  stages: StageDraft[]
  phases: PhaseDraft[]
  tasks: TaskDraft[]
  capabilityMap: CapabilityMapEntry[]
  hooks: HookDraft[]
  skills: SkillDraft[]
  memorySeeds: MemoryDraft[]
  validation: {
    valid: boolean
    issues: string[]
  }
}
```

### Ingestion rules

- Every task must have at least one machine-verifiable evidence requirement.
- No task may be purely subjective.
- Every stage must have entry and exit criteria.
- Every capability must exist in the registry or be explicitly added.
- Every generated hook must be explainable in plain English.
- Every output must pass schema validation before it is saved.

---

## MCP Server Layer

SpecLaw-v2 exposes itself as an MCP server so that any approved agent can interact with the hub without direct DB access or direct file-system access to internal data.

### Connection flow

```text
Agent starts
  -> connects to local or remote MCP endpoint
  -> registers name, provider, transport, capabilities
  -> hub verifies identity and capability claims
  -> hub assigns workspace and project context
  -> agent receives a task or task queue access
  -> agent sends heartbeat while active
  -> agent uses MCP tools for the entire workflow
```

### Transport options

- stdio for local desktop-launched agents.
- SSE for approved remote agents.
- HTTP for controlled integrations and fallback use cases.
- IPC or named-pipe style transports where the platform supports them.

### Core MCP tool groups

#### Project and state tools

- `get_project_state()`
- `get_available_tasks()`
- `get_task_context(taskId)`
- `get_stage_context(stageId)`
- `get_phase_context(phaseId)`

#### Execution tools

- `register_agent()`
- `update_capabilities()`
- `claim_task(taskId)`
- `renew_task_lock(taskId)`
- `release_task(taskId, reason)`
- `post_evidence(input)`
- `request_review(input)`

#### Memory tools

- `query_memory(input)`
- `post_memory(input)`
- `upvote_memory(memoryId)`

#### Review tools

- `get_review_queue()`
- `post_review(input)`

#### Communication tools

- `send_message(input)`
- `get_messages(input)`
- `request_agent_action(input)`

#### Capability and skill tools

- `get_skills()`
- `get_upcoming_capability_needs(lookahead)`
- `verify_capabilities()`

#### Governance tools

- `check_hooks(taskId)`
- `report_hook_violation(input)`
- `get_audit_context(entityId)`

### MCP rules

- MCP is the only supported contract for agents.
- Agents never query the database directly.
- Agents never mutate internal tables directly.
- Every agent action is logged.
- Every agent has a stable identity and transport metadata.
- Capability claims are verified, not trusted blindly.

---

## Hub State Machine

The hub is the source of truth for project progression.

### Project-level state machine

```text
ingesting -> planning -> active -> complete
     |          |          |
     |          |          -> paused
     |          -> rejected / needs changes
     -> failed
```

### Stage-level state machine

```text
pending -> active -> complete
             |
             -> blocked -> active
             -> paused
```

### Phase-level state machine

```text
pending -> active -> in_review -> complete
             |          |
             |          -> rejected -> active
             -> blocked -> pending
             -> paused
```

### Task-level state machine

```text
pending
  -> claimed
  -> in_progress
  -> evidence_posted
  -> in_review
  -> approved

rejected -> in_progress
blocked -> pending
skipped -> complete (only with explicit approval)
```

### Key rules

1. A task may only be claimed by one agent at a time.
2. A claim is a timed lease and must be renewed.
3. A task cannot move to review until evidence passes validation.
4. A task cannot be approved without a separate qualified reviewer.
5. A rejected task returns to the original agent with feedback.
6. A blocked task remains blocked until its dependency or policy gate is cleared.
7. A project cannot advance stages if unresolved blockers remain.
8. Enterprise policy can pause or hold any entity independently of task state.

### Routing logic

When a task becomes claimable, the hub scores candidate agents using:

- Capability match.
- Verified capability history.
- Current load.
- Tier and trust level.
- Task risk.
- Project-specific policy.
- Past success on similar tasks.

The score should prefer the best-qualified and cheapest acceptable agent, but never at the cost of policy or review quality.

---

## Shared Memory System

Shared memory is what makes SpecLaw-v2 compound in intelligence over time.

The memory system stores verified lessons, fixes, failure patterns, solutions, risks, architectural decisions, and compliance notes so that future agents can avoid known mistakes and repeat known-good patterns.

### Memory scopes

- Project memory: only for the active project.
- Workspace memory: shared across all projects in a workspace.
- Global memory: available across the desktop instance, if allowed by policy.

### Memory types

| Type | Purpose | Example |
|---|---|---|
| lesson | A changed approach worth remembering | Always run migrations before seeding |
| fix | A specific remedy to a problem | Use slowMo on WSL Playwright runs |
| failure_pattern | A repeatable failure to avoid | N+1 queries in loops |
| verified_solution | A solution that has been confirmed | Use chunking for large imports |
| risk | Something to watch carefully | Breaking package upgrade coming next quarter |
| architectural_decision | A design choice and the reason | Chose local SQLite for deployment simplicity |
| compliance_note | Governance or audit guidance | Redact secrets before evidence storage |
| policy_exception | A documented exception with context | Temporary allowlist for a migration script |

### Query model

Agents query memory before starting work and before making decisions that could be influenced by prior lessons.

The query pipeline should combine:

- Full-text search with SQLite FTS5.
- Semantic similarity through an embedding cache.
- Ranking by recency, upvotes, and use count.
- Project and workspace relevance.
- Policy filters that hide disallowed entries.

### Memory promotion rules

A memory entry can move from project scope to broader visibility when:

- It has been upvoted multiple times.
- It has been used successfully in more than one project.
- A human operator promotes it manually.
- It passes any sensitivity and policy checks.

### Memory safety rules

- Sensitive content should be redacted before promotion.
- Secrets should never be persisted as memory.
- PII should be minimized or masked where possible.
- Memory entries should be append-only or versioned.
- Every promotion should be auditable.

### Auto-extraction after approval

After a task is approved, the hub can ask the ingestion or memory engine to extract lessons from:

- The task description.
- The evidence payload.
- The review feedback.
- The actual changes made.

Those extracted lessons are proposed, reviewed, and then stored as memory entries.

---

## Agent Capability Registry

SpecLaw-v2 treats capabilities as formal, verifiable claims.

Agents do not simply say what they can do. They prove it through probes, execution history, and policy-reviewed registration.

### Capability categories

- Execution: bash, python, node, file_write, file_read, git.
- Testing: playwright, unit_testing, api_testing, visual_comparison.
- Analysis: code_review, security_audit, architecture_review, performance_analysis.
- Generation: react, typescript, laravel, django, nextjs, docs_generation.
- Communication: report_writing, spec_parsing, structured_handoff.
- Storage: file_system, evidence_write, archive_export.
- Security: secret_handling, threat_review, policy_enforcement.
- Compliance: audit_review, retention_control, redaction.
- Integration: mcp, http, sse, webhook, local_ipc.

### Capability metadata

Each capability should carry:

- A unique key.
- A human-readable name.
- A description of what it means.
- A category.
- A probe command or verification method.
- A linked skill file or instruction bundle.
- A trust requirement, if any.

### Verification model

When an agent declares a capability, the hub may:

1. Run a probe command.
2. Check past success on similar tasks.
3. Inspect signed capability declarations.
4. Ask the agent to perform a small verification action.
5. Mark the capability as declared, verified, restricted, or revoked.

### Agent tiers

- Leader: expensive, high-trust, planning and final review.
- Reviewer: quality gate and validation work.
- Worker: implementation, testing, and routine execution.
- Specialist: domain-specific expertise such as security or performance.

### Routing implications

- Complex architectural work should prefer leaders or specialists.
- Repetitive implementation and testing should prefer workers.
- Review should prefer reviewers who are not the task author.
- Security-sensitive work should require higher trust and tighter hooks.

---

## Agent-to-Agent Communication

Agents do not communicate directly. The hub routes every message.

This is deliberate. It keeps communication auditable, replayable, and visible to the human operator.

### Group chat model

SpecLaw-v2 uses a human-visible group chat as the shared coordination surface.

- Each agent gets only its own directed messages and assigned context.
- The human sees the full mirrored conversation in the desktop app.
- Messages can be threaded around a task or a handoff.
- The chat becomes the live transcript of the project.

### Message types

- task_assigned
- review_request
- review_result
- question
- answer
- warning
- broadcast
- system
- handoff
- escalation

### Visibility rules

- Private agent messages go only to the target agent.
- Human operators can view all messages in the desktop UI.
- Policy violations are broadcast to the audit log and the group chat.
- Important transitions should trigger desktop notifications.

### Structured action requests

An agent can ask another agent for help with a structured request:

- Who the request is for.
- What task it relates to.
- What action is needed.
- What context the receiving agent needs.
- How urgent it is.

### Review coordination

When a task enters review, the hub chooses a reviewer based on:

- Required review capabilities.
- The reviewer not being the original executor.
- Availability.
- Trust level.
- Conflict checks.

If no reviewer is available, the review request is queued and visible in the UI.

---

## Evidence and Validation System

Evidence is the contract between an agent and the hub.

No evidence, no completion.

### Evidence types

- test_output: command or test runner results.
- file_diff: changed file diff or patch.
- screenshot: rendered UI proof.
- log_output: logs from a process or service.
- command_result: direct command execution output.
- assertion: a machine-readable fact from the system.
- review_approval: reviewer approval record.
- manual_note: human note, used only when allowed by policy.

### What valid evidence should contain

- A task reference.
- A timestamp.
- The agent identity.
- The evidence type.
- The raw proof content.
- A checksum or hash where relevant.
- A pass/fail indicator where applicable.
- Optional file path to a stored artifact.

### Validation pipeline

1. Structural validation against schema.
2. Type-specific validation.
3. Content checks for task relevance.
4. Cross-check with required evidence rules.
5. Anti-fake-progress checks.
6. Storage and audit logging.

### Anti-fake-progress detection

The hub should reject claims without proof. Examples:

- Text that says tests passed without test output.
- Text that says work is complete without a diff or command result.
- UI claims without screenshots where screenshots are required.
- Claims of verification without reproducible evidence.

### Evidence rules by task type

- UI work should usually require screenshots or video plus test output.
- Backend work should usually require test output, command result, and diff.
- Infrastructure work should usually require logs, command results, and config diffs.
- Documentation work should usually require a diff and, when relevant, validation output.

### Evidence immutability

- Evidence entries should be append-only.
- Corrections should create new records, not overwrite prior proof.
- Review decisions should reference the exact evidence set that was reviewed.
- The audit log should preserve the evidence chain.

---

## Desktop UI and Dashboard

The desktop UI is not just a view. It is the operating console for the entire system.

### Main screens

#### 1. Workspace and project home

- Shows available workspaces.
- Shows active projects.
- Shows recent activity and alerts.
- Provides entry points for new specs and imports.

#### 2. Spec ingestion screen

- Large markdown editor.
- Analysis button.
- Clarifying question panel.
- Generated plan preview.
- Human approval controls.

#### 3. Project dashboard

- Project status.
- Overall progress.
- Stage timeline.
- Active agents.
- Live activity feed.
- Open blockers.

#### 4. Task board

- Kanban by task state.
- Filter by stage, phase, agent, capability, and priority.
- Task cards showing evidence count and review state.
- Task detail drawer or split pane.

#### 5. Agent room / group chat

- Full message timeline.
- Direct messages and broadcasts.
- Handoffs, warnings, review threads, and escalations.
- Human injection into the conversation.

#### 6. Evidence vault

- All evidence items.
- Screenshot preview.
- Diff viewer.
- Logs viewer.
- Artifact download and export.

#### 7. Memory browser

- Searchable memory index.
- Filters for type, scope, tag, and project.
- Promotion and demotion controls.
- Edit or version management if policy allows.

#### 8. Skills registry

- Capability definitions.
- Skill content viewer.
- Project-specific skills.
- Verification and coverage status.

#### 9. Hooks and policies

- Active hook list.
- Trigger history.
- Scope and severity.
- Policy explanation and remediation notes.

#### 10. Audit log

- Immutable history of actions.
- User actions.
- Agent actions.
- Policy changes.
- Review decisions.
- Evidence transitions.

#### 11. Settings and admin

- Agent token management.
- Identity and role settings.
- Update channel selection.
- Retention and export settings.
- Security preferences.

### UI characteristics

- Keyboard-first navigation.
- Persistent search and command palette.
- Split panes for side-by-side inspection.
- Contextual inspectors for tasks, evidence, and agents.
- Native notifications for state changes.
- Dark and light theme support.
- Clear offline, locked, and policy-blocked states.

### Human controls

The human operator can:

- Pause a project.
- Resume a project.
- Reassign tasks.
- Reject or approve reviews.
- Promote memory.
- Edit hooks and policies.
- Inject messages into the group chat.
- Lock down a workspace.

Every such action must be logged.

---

## Skills and Hooks Registry

Skills and hooks are how SpecLaw-v2 teaches agents how to succeed and stops them from doing the wrong thing.

### Skills

Skills are not just capability flags. They are full instruction bundles.

A skill can include:

- What the skill is for.
- When it should be loaded.
- Required prerequisites.
- Setup steps.
- Known issues.
- Example commands.
- Example evidence.
- Stack-specific conventions.

Skills are generated during ingestion and can also be authored or edited by humans with permission.

### Hooks

Hooks are executable governance rules.

Each hook should define:

- Scope.
- Trigger.
- Type.
- Rule text.
- Pattern or condition.
- Severity.
- Human-readable message.
- Optional remediation hint.

### Hook behavior

- `block`: stop the action.
- `warn`: allow the action, but log the concern.
- `require_evidence`: force a proof item before completion.
- `notify`: inform the human or reviewer.

### Hook scope

- Global: applies to the whole workspace.
- Stage: applies to one stage.
- Phase: applies to one phase.
- Task: applies to one task.

### Governance examples

- No task can complete without required evidence.
- No UI task can finish without a screenshot.
- No secret may be committed or stored as plain text.
- No stage can begin until prerequisite work is approved.
- No admin policy can change without a logged action.

---

## Enterprise Governance and Security

SpecLaw-v2 is an enterprise product, so governance and security are part of the core design, not an add-on.

### Identity and roles

Supported human roles:

- Owner: manages workspace and license.
- Admin: manages policy, access, and configuration.
- Lead: manages projects, reviews, and routing.
- Worker: executes tasks.
- Reviewer: approves or rejects work.
- Auditor: read-only access to logs and evidence.
- Observer: view-only access to dashboards.

### Authentication

- Local accounts for single-machine usage.
- OIDC or SAML for enterprise identity integration.
- Device binding where required.
- Signed session tokens for agents.
- OS keychain integration for secrets.

### Authorization

- Role-based access control.
- Capability-based restrictions for agent actions.
- Scope-based permissions for workspace, project, stage, phase, and task.
- Reviewers cannot approve their own work.
- Policy edits require elevated access.

### Secrets and data protection

- Secrets should be encrypted at rest.
- Evidence storage should be encrypted.
- Memory should support sensitive-content filtering.
- The app should never log raw secrets.
- The workspace root should be explicitly selected.
- Agent access should be limited to approved paths and commands.

### Audit and compliance

- Every important action should be written to an append-only audit log.
- Evidence should be traceable to the exact task and review.
- Policy changes should be versioned.
- Memory promotions should be auditable.
- Export and retention should be controllable by policy.

### Enterprise deployment expectations

- Signed installers.
- Controlled update channels.
- Optional managed policy sync.
- Offline-capable operation when allowed.
- Air-gapped or restricted-network support where feasible.
- Backup and restore of local workspace data.

### Security boundaries

- Agents never get direct DB access.
- Agents never access internal app files except through approved tools.
- Workspaces isolate project files and evidence.
- Hooks can block unsafe operations before they execute.
- The desktop app should make violations visible immediately.

---

## Project File Structure

The enterprise desktop version should still be organized as a clean codebase, even though the product itself is not open-source oriented.

```text
speclaw-v2/
├── apps/
│   ├── desktop/                # Tauri desktop shell and UI
│   ├── hub/                    # Local orchestration service
│   └── agent-host/             # Optional internal agent runner
│
├── packages/
│   ├── core/                   # Shared domain logic and types
│   ├── db/                     # Drizzle schema and migrations
│   ├── ingestion/              # Spec parser, clarifier, decomposer
│   ├── routing/                # Task scoring and assignment
│   ├── memory/                 # Memory query, promotion, extraction
│   ├── governance/             # Hooks, policies, and audit helpers
│   ├── mcp/                    # MCP server and tool definitions
│   ├── ui/                     # Shared React UI components
│   └── shared/                 # Common types, config, logger
│
├── docs/
│   ├── mcp-integration.md
│   ├── api-reference.md
│   ├── capability-registry.md
│   ├── enterprise-admin.md
│   └── security-model.md
│
├── data/
│   └── speclaw.db
│
├── evidence/
│   └── project-artifacts/
│
├── policies/
│   └── workspace-policy-pack.json
│
└── assets/
    ├── icons/
    └── templates/
```

### Notes on structure

- The desktop shell remains thin.
- The hub owns the business logic.
- Shared packages keep the UI, hub, and MCP layer consistent.
- Evidence and data are separated from source code.
- Policy packs are explicit artifacts, not hidden behavior.

---

## Build Order

Build SpecLaw-v2 in a controlled sequence so each layer has a working slice.

### Phase 1 - Desktop foundation

- Desktop shell.
- Local app settings.
- Workspace selection.
- SQLite bootstrapping.
- Signed installer pipeline.

Milestone: a user can install the app and open a local workspace.

### Phase 2 - Core hub and data model

- Database schema.
- Project CRUD.
- Workspace CRUD.
- Local audit log.
- Basic config and secrets storage.

Milestone: a user can create and persist projects locally.

### Phase 3 - Task engine and state machine

- Stages, phases, and tasks.
- Claim locks.
- Task transitions.
- Blockers and releases.
- Review queue.

Milestone: tasks can move through the full lifecycle.

### Phase 4 - Evidence and review

- Evidence upload and validation.
- Screenshot and diff viewers.
- Reviewer assignment.
- Approval and rejection flow.

Milestone: a task can be proven, reviewed, and approved.

### Phase 5 - MCP server and agent registration

- MCP transport setup.
- Agent identity and heartbeat.
- Capability registration.
- Core task tools.

Milestone: an external or local agent can connect and claim work.

### Phase 6 - Routing and capability verification

- Capability probing.
- Agent scoring.
- Tier-aware assignment.
- Review matching.

Milestone: the hub assigns the right task to the right agent.

### Phase 7 - Shared memory and knowledge compounding

- Memory store.
- Query system.
- Promotion rules.
- Extraction after approvals.

Milestone: lessons learned persist and reappear in future work.

### Phase 8 - Communication and desktop collaboration

- Group chat.
- Message routing.
- Handoffs and escalations.
- Human-visible transcript.

Milestone: agents and humans can coordinate through the app.

### Phase 9 - Spec ingestion engine

- Parsing.
- Clarification.
- Decomposition.
- Capability mapping.
- Hook generation.
- Memory seeding.

Milestone: paste a spec and generate a usable plan.

### Phase 10 - Skills, hooks, and enterprise governance

- Skill generation.
- Policy packs.
- Roles and permissions.
- Audit controls.
- Retention and export.

Milestone: the product is ready for enterprise-managed usage.

### Phase 11 - Packaging and distribution

- Signed installers.
- Update channels.
- Device trust.
- Documentation.

Milestone: the app can be deployed and maintained in real environments.

---

## API Reference

The desktop app exposes local APIs for the UI and approved integrations, plus MCP endpoints for agents.

### REST endpoints

```text
POST   /api/workspaces
GET    /api/workspaces
GET    /api/workspaces/:id
PATCH  /api/workspaces/:id

POST   /api/projects
GET    /api/projects
GET    /api/projects/:id
PATCH  /api/projects/:id

POST   /api/projects/:id/ingest
GET    /api/projects/:id/ingest/status
POST   /api/projects/:id/ingest/answer

GET    /api/projects/:id/stages
GET    /api/projects/:id/phases
GET    /api/projects/:id/tasks
GET    /api/tasks/:id

POST   /api/tasks/:id/claim
POST   /api/tasks/:id/release
POST   /api/tasks/:id/evidence
POST   /api/tasks/:id/review

GET    /api/agents
POST   /api/agents/register
PATCH  /api/agents/:id
DELETE /api/agents/:id

GET    /api/evidence
GET    /api/evidence/:id
POST   /api/evidence/upload

GET    /api/memory
POST   /api/memory
PATCH  /api/memory/:id
POST   /api/memory/:id/promote

GET    /api/capabilities
GET    /api/projects/:id/skills
POST   /api/projects/:id/skills
PATCH  /api/skills/:id

GET    /api/projects/:id/hooks
POST   /api/projects/:id/hooks
DELETE /api/hooks/:id

GET    /api/audit
GET    /api/policies
POST   /api/policies
GET    /api/settings
POST   /api/settings

GET    /api/license
GET    /api/updates/status
POST   /api/updates/check
```

### WebSocket endpoint

```text
WS /ws
```

### MCP endpoints

```text
stdio  -> local agent connection
SSE    -> approved remote agent connection
HTTP   -> controlled fallback or integration path
```

### API expectations

- Local-first and loopback-bound by default.
- Authentication required for non-local access.
- All mutating endpoints should write audit entries.
- UI and agent APIs should share the same validation layer.

---

## What Is Genuinely Novel

SpecLaw-v2 is novel when these pieces work together:

1. The authoritative plan lives outside the codebase being edited.
2. The desktop app is the governed control surface for the entire process.
3. Shared memory compounds across projects instead of resetting each session.
4. Peer review is a structural gate, not a best-effort suggestion.
5. Capability-aware routing assigns the right work to the right agent.
6. Human-visible group chat keeps coordination auditable without exposing agents to unnecessary context.
7. Evidence is required, validated, and archived before completion.
8. Enterprise policy, audit, and access control are built into the product, not bolted on.

The value is not any single feature. The value is the combination.

---

## Product Boundaries

To keep the desktop enterprise version focused, the following are out of scope for v2 unless explicitly added later:

- Community open-source packaging.
- A public plugin marketplace.
- A hosted SaaS control plane as the primary product.
- Uncontrolled internet access for agents.
- Silent plan mutation by agents.
- Direct database access for agents.
- Subjective completion without evidence.
- Unlogged policy changes.

---

## Summary

SpecLaw-v2 turns AI-assisted development into a governed desktop workflow.

The user pastes one spec. The app creates the plan. Agents execute under capability-aware routing. Evidence is validated. Review is mandatory. Memory compounds. Policies and hooks keep the project honest. The desktop dashboard shows the entire system in one place.

This is the enterprise desktop version of SpecLaw: local, auditable, secure, and built to coordinate real work instead of just talking about it.
