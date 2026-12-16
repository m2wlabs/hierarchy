# SpecLaw — The Agent Coordination Brain
### Engineering Specification v1.0

> **What it is:** A provider-agnostic, persistent intelligence layer that turns a raw specification
> into an executable, stage-gated project plan — and coordinates any number of AI agents from any
> provider to complete it, with shared memory, peer review, and enforced evidence gates.
>
> **What it is not:** A plugin, a project folder scaffold, a single-provider tool, or another wrapper
> around a chat interface.

---

## Table of Contents

1. [Vision and Core Principles](#1-vision-and-core-principles)
2. [System Architecture Overview](#2-system-architecture-overview)
3. [Technology Stack](#3-technology-stack)
4. [Data Model](#4-data-model)
5. [The Spec Ingestion Engine](#5-the-spec-ingestion-engine)
6. [MCP Server Layer](#6-mcp-server-layer)
7. [Hub State Machine](#7-hub-state-machine)
8. [Shared Memory System](#8-shared-memory-system)
9. [Agent Capability Registry](#9-agent-capability-registry)
10. [Agent-to-Agent Communication](#10-agent-to-agent-communication)
11. [Evidence and Validation System](#11-evidence-and-validation-system)
12. [Web UI — The Dashboard](#12-web-ui--the-dashboard)
13. [Skills and Hooks Registry](#13-skills-and-hooks-registry)
14. [Project File Structure](#14-project-file-structure)
15. [Build Order](#15-build-order)
16. [API Reference](#16-api-reference)

---

## 1. Vision and Core Principles

### What problem this solves

Every multi-agent AI system today has the same failure modes:

- **Plan drift**: agents read the plan once, then do what they think is right
- **Memory loss**: each session starts from zero; lessons learned are discarded
- **Provider lock-in**: you're either on one tool or you're duct-taping APIs together
- **Fake completion**: agents claim work is done without verifiable evidence
- **No collaboration**: "multi-agent" usually means parallel isolation, not actual teamwork
- **Plan lives in the codebase**: messy, gets stale, agents modify it, chaos ensues

### What SpecLaw does differently

**The spec is the law.** A user pastes a single markdown file. SpecLaw's ingestion engine
transforms it into a structured, executable plan. That plan lives in SpecLaw permanently —
not in the codebase. Agents don't own the plan. They serve it.

**Agents are workers, not owners.** Any agent — Claude Code, a GPT CLI, a Gemini script,
a custom LangChain bot — connects via MCP. SpecLaw tells each agent exactly what to do,
in what order, with what tools. The agent works and posts evidence. SpecLaw validates
and advances state. The agent cannot skip steps, claim false progress, or bypass gates.

**Memory compounds.** Every lesson, fix, failure pattern, and verified solution goes into
the shared memory layer. Agents query it before acting. The longer SpecLaw runs, the
smarter every agent connected to it becomes.

**Peer review is mandatory.** No task moves to complete without a second agent reviewing
the evidence. SpecLaw routes review requests to agents with the right capabilities.

**One user action.** Paste spec. Connect agents. Watch it build.

### Core principles

1. **The plan is inviolable.** Agents adapt their approach, never the plan.
2. **Evidence is not optional.** Every task completion requires machine-readable proof.
3. **Memory is shared and permanent.** No agent starts from zero.
4. **Providers are interchangeable.** The MCP protocol is the only contract.
5. **Review is structural.** Peer review is baked into the state machine, not hoped for.
6. **The hub is the single source of truth.** Codebases are workspaces. SpecLaw is reality.

---

## 2. System Architecture Overview

```
┌─────────────────────────────────────────────────────────────────┐
│                        USER INTERFACE                           │
│   Spec Ingestion · Project Dashboard · Agent Chat · Evidence    │
│   Task Board · Skills Registry · Memory Browser · Settings      │
└───────────────────────────┬─────────────────────────────────────┘
                            │ HTTP + WebSocket
┌───────────────────────────▼─────────────────────────────────────┐
│                       SPECLAW HUB (Core)                        │
│                                                                 │
│  ┌─────────────────┐  ┌──────────────────┐  ┌───────────────┐  │
│  │ Spec Ingestion  │  │  State Machine   │  │  Task Router  │  │
│  │    Engine       │  │  (stage/phase/   │  │  (capability- │  │
│  │ (AI-powered)    │  │   task gates)    │  │   aware)      │  │
│  └─────────────────┘  └──────────────────┘  └───────────────┘  │
│                                                                 │
│  ┌─────────────────┐  ┌──────────────────┐  ┌───────────────┐  │
│  │  Shared Memory  │  │ Evidence Store   │  │  Message Bus  │  │
│  │  (lessons,      │  │ (proof, logs,    │  │  (agent-to-   │  │
│  │   fixes, risks) │  │  screenshots)    │  │   agent chat) │  │
│  └─────────────────┘  └──────────────────┘  └───────────────┘  │
│                                                                 │
│  ┌─────────────────┐  ┌──────────────────┐  ┌───────────────┐  │
│  │  Capability     │  │  Skills &        │  │  Codebase     │  │
│  │  Registry       │  │  Hooks Registry  │  │  Sync Layer   │  │
│  └─────────────────┘  └──────────────────┘  └───────────────┘  │
└───────────────────────────┬─────────────────────────────────────┘
                            │ MCP Protocol (stdio / SSE / HTTP)
          ┌─────────────────┼──────────────────┬────────────────┐
          ▼                 ▼                  ▼                ▼
   ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐
   │ Claude Code │  │  Cursor AI  │  │  GPT-4 CLI  │  │Custom Agent │
   │  (agent-1)  │  │  (agent-2)  │  │  (agent-3)  │  │  (agent-N)  │
   └─────────────┘  └─────────────┘  └─────────────┘  └─────────────┘
         │                 │                  │                │
         └─────────────────┴──────────────────┴────────────────┘
                                 │
                          ┌──────▼──────┐
                          │  Codebase   │
                          │ (workspace) │
                          └─────────────┘
```

---

## 3. Technology Stack

### Hub (Backend)

| Concern | Choice | Reason |
|---------|--------|--------|
| Runtime | Node.js 22 + TypeScript | MCP SDK is TypeScript-first; ecosystem fit |
| Framework | Fastify | Fast, low overhead, good plugin system |
| MCP Server | `@modelcontextprotocol/sdk` | Official SDK; stdio + SSE transport |
| Database | SQLite via Drizzle ORM | Structured, queryable, zero ops, file-based |
| Real-time | `ws` (native WebSocket) | No overhead for dashboard push |
| AI calls | Anthropic SDK | Spec ingestion engine uses Claude |
| Job queue | `p-queue` | In-process, no Redis needed in v1 |
| Validation | Zod | Runtime type safety on all inputs |
| File system | `fs-extra` | Evidence file handling |

### Web UI (Dashboard)

| Concern | Choice | Reason |
|---------|--------|--------|
| Framework | React 19 + Vite | Fast dev, no SSR complexity needed |
| Styling | Tailwind CSS + CSS variables | Utility-first, themeable |
| State | Zustand | Simple, no boilerplate |
| WebSocket | Native browser WS | No lib needed |
| Charts | Recharts | Simple, React-native |
| Code blocks | Shiki | Syntax highlighting for evidence/code |
| Markdown | react-markdown | Render spec and memory documents |

### Transport

| Scenario | Transport |
|----------|-----------|
| Claude Code (local) | stdio MCP |
| Remote agent / cloud | SSE (Server-Sent Events) MCP |
| Dashboard | WebSocket |
| Agent REST fallback | HTTP API |

---

## 4. Data Model

### Core entities (SQLite via Drizzle)

```typescript
// projects — one per spec paste
projects {
  id: text (uuid, pk)
  name: text
  description: text
  rawSpec: text                // original pasted markdown
  parsedPlan: text (JSON)      // output of ingestion engine
  status: enum(
    'ingesting' | 'planning' |
    'active' | 'paused' | 'complete' | 'failed'
  )
  currentStageId: text (fk → stages)
  createdAt: integer
  updatedAt: integer
}

// stages — top-level milestones (generated from spec)
stages {
  id: text (uuid, pk)
  projectId: text (fk → projects)
  index: integer               // execution order
  name: text
  objective: text
  status: enum('pending' | 'active' | 'complete' | 'blocked')
  entryCriteria: text (JSON)   // array of conditions
  exitCriteria: text (JSON)    // array of conditions that must be true
  requiredCapabilities: text (JSON) // what agent skills are needed
  createdAt: integer
}

// phases — units inside stages
phases {
  id: text (uuid, pk)
  stageId: text (fk → stages)
  projectId: text (fk → projects)
  index: integer
  name: text
  objective: text
  status: enum('pending' | 'active' | 'in_review' | 'complete' | 'blocked')
  requiredCapabilities: text (JSON)
  assignedAgentId: text (fk → agents, nullable)
  reviewerAgentId: text (fk → agents, nullable)
  evidenceRequired: text (JSON) // what proof must exist
  createdAt: integer
}

// tasks — atomic work items inside phases
tasks {
  id: text (uuid, pk)
  phaseId: text (fk → phases)
  stageId: text (fk → stages)
  projectId: text (fk → projects)
  index: integer
  title: text
  description: text
  status: enum(
    'pending' | 'claimed' | 'in_progress' |
    'evidence_posted' | 'in_review' |
    'approved' | 'rejected' | 'blocked' | 'skipped'
  )
  assignedAgentId: text (nullable)
  reviewerAgentId: text (nullable)
  requiredCapabilities: text (JSON)
  forbiddenPatterns: text (JSON)  // hook rules for this task
  claimedAt: integer (nullable)
  completedAt: integer (nullable)
  lockedUntil: integer (nullable) // claim lock timeout
}

// agents — registered connected agents
agents {
  id: text (uuid, pk)
  name: text                    // e.g. "claude-code-session-1"
  provider: text                // "anthropic" | "openai" | "google" | "custom"
  transport: enum('stdio' | 'sse' | 'http')
  status: enum('connecting' | 'active' | 'idle' | 'disconnected')
  capabilities: text (JSON)     // declared capability set
  verifiedCapabilities: text (JSON) // hub-verified capability set
  currentTaskId: text (nullable)
  activeProjectId: text (nullable)
  sessionStartedAt: integer
  lastHeartbeatAt: integer
  messageCount: integer
  tasksCompleted: integer
  tasksRejected: integer
}

// evidence — proof attached to task completions
evidence {
  id: text (uuid, pk)
  taskId: text (fk → tasks)
  agentId: text (fk → agents)
  projectId: text (fk → projects)
  type: enum(
    'test_output' | 'file_diff' | 'screenshot' |
    'log_output' | 'command_result' | 'assertion' |
    'review_approval' | 'manual_note'
  )
  content: text                 // the actual proof content
  filePath: text (nullable)     // if a file was saved
  passed: integer (boolean)
  createdAt: integer
}

// messages — agent-to-agent and agent-to-hub communication
messages {
  id: text (uuid, pk)
  projectId: text (fk → projects)
  fromAgentId: text (fk → agents, nullable) // null = hub
  toAgentId: text (fk → agents, nullable)   // null = broadcast
  taskId: text (nullable)
  type: enum(
    'task_assigned' | 'review_request' | 'review_result' |
    'question' | 'answer' | 'warning' | 'broadcast' | 'system'
  )
  content: text
  metadata: text (JSON)
  readAt: integer (nullable)
  createdAt: integer
}

// memory — shared persistent intelligence layer
memory {
  id: text (uuid, pk)
  projectId: text (nullable)    // null = global across all projects
  type: enum(
    'lesson' | 'fix' | 'failure_pattern' |
    'verified_solution' | 'risk' | 'architectural_decision'
  )
  title: text
  content: text
  sourceTaskId: text (nullable)
  sourceAgentId: text (nullable)
  tags: text (JSON)             // searchable tags
  useCount: integer             // how many times agents queried this
  promotedAt: integer (nullable)  // when it became global
  createdAt: integer
}

// capabilities — the capability/skill definition registry
capabilities {
  id: text (uuid, pk)
  key: text (unique)            // e.g. "playwright", "bash", "python", "file_write"
  name: text
  description: text
  category: enum(
    'execution' | 'testing' | 'analysis' |
    'generation' | 'communication' | 'storage'
  )
  probeCommand: text (nullable) // command to verify capability works
  skillFileRef: text (nullable) // path to SKILL.md equivalent
}

// hooks — enforced rules per stage/phase/task
hooks {
  id: text (uuid, pk)
  projectId: text (fk → projects)
  scope: enum('global' | 'stage' | 'phase' | 'task')
  scopeId: text (nullable)
  trigger: enum('before_claim' | 'before_complete' | 'before_review' | 'after_complete')
  type: enum('block' | 'warn' | 'require_evidence' | 'notify')
  rule: text                    // human-readable rule
  pattern: text (nullable)      // regex or JSON pattern to match
  message: text                 // shown when hook fires
}

// project_skills — skills mapped to a project's needs
project_skills {
  id: text (uuid, pk)
  projectId: text (fk → projects)
  capabilityKey: text
  usageContext: text            // when and why this skill is needed
  requiredForStages: text (JSON) // array of stage ids
  skillContent: text            // the actual SKILL.md content
}
```

---

## 5. The Spec Ingestion Engine

This is SpecLaw's most important and most sophisticated component. It takes a raw markdown spec and
produces the entire project execution plan. It is itself an AI agent running inside SpecLaw.

### Input

A single markdown file containing anything the user knows about the project:
- What needs to be built
- Tech stack preferences
- Constraints and non-negotiables
- Existing codebase context
- Team setup
- Anything else

The engine handles ambiguity — it will ask clarifying questions before finalising the plan.

### Process

```
Raw spec.md
    │
    ▼
Phase 1: PARSE
  Extract: objective, tech stack, constraints, scope, unknowns
  Identify: what's clear vs what needs clarification
    │
    ▼
Phase 2: CLARIFY (if needed)
  SpecLaw asks the user up to 10 targeted questions via UI
  Answers are merged back into the spec context
    │
    ▼
Phase 3: DECOMPOSE
  Generate stages (fixed milestones)
  Generate phases per stage (operational units)
  Generate tasks per phase (atomic work items)
  For each: entry criteria, exit criteria, required capabilities
    │
    ▼
Phase 4: CAPABILITY MAPPING
  For each stage/phase/task, determine:
  - What agent capabilities are required
  - What skills are needed (and generate SKILL.md content)
  - What hooks should block bad behavior
  - What evidence is required for completion
    │
    ▼
Phase 5: HOOK GENERATION
  Generate enforcement rules for the project:
  - What patterns are forbidden (hardcoded data, cross-module access, etc.)
  - What must exist before task completion (tests, proof, etc.)
  - What ordering must be respected (media before content, auth before admin, etc.)
    │
    ▼
Phase 6: MEMORY SEEDING
  Pre-populate shared memory with:
  - Known architectural risks for this tech stack
  - Common failure patterns
  - Verified solutions from similar project types
    │
    ▼
Output: Complete SpecLaw project plan (stored in DB, never in codebase)
```

### Ingestion engine prompt structure

```typescript
const ingestionSystemPrompt = `
You are the SpecLaw ingestion engine. Your job is to transform a raw project specification
into a fully structured, stage-gated execution plan that AI agents will follow.

You must produce:
1. A list of stages (fixed milestones, 5-15 total)
2. Phases within each stage (2-8 per stage)
3. Tasks within each phase (2-10 per phase, atomic and verifiable)
4. For each task: required capabilities, forbidden patterns, evidence requirements
5. Global hook rules that enforce project-specific constraints
6. Required skills for the project with usage context
7. Initial memory entries (known risks, common fixes for this stack)

Rules:
- Every task must have at least one evidence requirement that is machine-verifiable
- No task may be purely subjective ("looks good")
- Capabilities must match the real capabilities in the registry
- Stages must have clear entry and exit criteria
- The plan must be executable by agents who have never spoken to the user

Output format: valid JSON matching the SpecLaw plan schema.
`;
```

---

## 6. MCP Server Layer

SpecLaw exposes itself as an MCP server. Any MCP-compatible agent connects and gets access to
the full tool set. This is the only interface agents use — no direct DB access, no REST calls,
no file system access to SpecLaw internals.

### Connection flow

```
Agent starts → Connects to SpecLaw MCP endpoint
             → Sends: register({ name, provider, capabilities })
             → Receives: agentId, projectContext, currentTask (if auto-assigned)
             → Sends heartbeat every 30s
             → Works using MCP tools
             → Hub tracks status in real-time
```

### MCP Transport configuration

```typescript
// For Claude Code (local) — stdio transport
{
  "mcpServers": {
    "speclaw": {
      "command": "node",
      "args": ["/path/to/speclaw/dist/mcp-server.js"],
      "env": {
        "SPECLAW_PROJECT_ID": "uuid-of-your-project",
        "SPECLAW_AGENT_NAME": "claude-code-session-1"
      }
    }
  }
}

// For remote agents — SSE transport
// Connect to: https://your-speclaw-instance.com/mcp/sse
// Headers: Authorization: Bearer <agent-token>
//          X-Project-ID: <project-uuid>
//          X-Agent-Name: <agent-name>
```

### Full MCP Tool Definitions

#### Project and state tools

```typescript
// Get the full current project state
get_project_state() → {
  project: { name, status, currentStage, currentPhase },
  progress: { stagesComplete, phasesComplete, tasksComplete, totalTasks },
  activeAgents: Agent[],
  myCurrentTask: Task | null,
  blockers: string[]
}

// Get all tasks available for claiming (matches agent capabilities)
get_available_tasks() → {
  tasks: Task[],  // filtered to agent's declared capabilities
  recommended: Task | null  // best match for this agent right now
}

// Get full context for a specific task
get_task_context(taskId: string) → {
  task: Task,
  phase: Phase,
  stage: Stage,
  requiredCapabilities: string[],
  forbiddenPatterns: string[],
  evidenceRequired: string[],
  relatedMemory: Memory[],  // relevant lessons from shared memory
  previousAttempts: Evidence[]
}
```

#### Task execution tools

```typescript
// Claim a task — locks it to this agent
claim_task(taskId: string) → {
  success: boolean,
  task: Task,
  lockedUntil: timestamp,  // 30 min default, renewable
  context: TaskContext,
  relevantMemory: Memory[]
}

// Renew claim lock (call before lockedUntil expires)
renew_task_lock(taskId: string) → {
  success: boolean,
  lockedUntil: timestamp
}

// Release a claimed task (if blocked or can't complete)
release_task(taskId: string, reason: string) → {
  success: boolean
}

// Post evidence for a completed task
post_evidence(input: {
  taskId: string,
  type: EvidenceType,
  content: string,         // the proof content
  passed: boolean,
  filePath?: string        // if saving a file
}) → {
  evidenceId: string,
  valid: boolean,          // did it pass hub validation rules?
  validationErrors: string[],
  nextStep: 'request_review' | 'more_evidence_needed'
}

// Request another agent to review completed work
request_review(input: {
  taskId: string,
  preferredCapabilities?: string[]  // what the reviewer should have
}) → {
  reviewRequestId: string,
  assignedReviewerAgentId: string | null,  // null if no reviewer available yet
  estimatedWait: number  // seconds
}
```

#### Memory tools

```typescript
// Query shared memory before starting work
query_memory(input: {
  query: string,          // natural language search
  tags?: string[],
  type?: MemoryType,
  limit?: number
}) → {
  results: Memory[],
  totalFound: number
}

// Post a new memory entry (lesson learned, fix, pattern)
post_memory(input: {
  type: MemoryType,
  title: string,
  content: string,
  tags: string[],
  taskId?: string
}) → {
  memoryId: string,
  promoted: boolean       // true if hub auto-promoted to global
}

// Mark a memory as useful (increases its ranking)
upvote_memory(memoryId: string) → { success: boolean }
```

#### Review tools

```typescript
// Get tasks currently awaiting review by this agent
get_review_queue() → {
  pending: ReviewRequest[]
}

// Submit a review result
post_review(input: {
  taskId: string,
  reviewRequestId: string,
  approved: boolean,
  feedback: string,         // required — even for approval
  evidenceIds: string[]     // which evidence was reviewed
}) → {
  success: boolean,
  taskStatus: TaskStatus,   // what the task state became
  nextTask?: Task           // hub may auto-assign next task
}
```

#### Agent communication tools

```typescript
// Send a message to a specific agent or broadcast
send_message(input: {
  toAgentId?: string,     // null = broadcast to all
  taskId?: string,
  type: MessageType,
  content: string
}) → {
  messageId: string,
  delivered: boolean
}

// Get messages directed at this agent
get_messages(input: {
  unreadOnly?: boolean,
  limit?: number
}) → {
  messages: Message[]
}

// Ask another agent a question (structured prompt request)
request_agent_action(input: {
  toAgentId: string,
  taskId: string,
  action: string,          // what you want them to do
  context: string,
  urgency: 'low' | 'normal' | 'high'
}) → {
  requestId: string,
  accepted: boolean
}
```

#### Capability and skills tools

```typescript
// Get the skills registry for this project
get_skills() → {
  skills: ProjectSkill[],  // with full SKILL.md content
  relevantToCurrentTask: ProjectSkill[]
}

// Get capabilities required for upcoming tasks (helps agent prepare)
get_upcoming_capability_needs(lookahead: number) → {
  upcoming: { task: Task, capabilities: string[] }[]
}

// Register/update agent capabilities
update_capabilities(capabilities: string[]) → {
  registered: string[],
  verified: string[],    // hub verified these work
  unknown: string[]      // not in capability registry
}
```

#### Hook and governance tools

```typescript
// Check what hooks would fire before claiming a task
check_hooks(taskId: string) → {
  hooks: Hook[],
  wouldBlock: boolean,
  warnings: string[]
}

// Report a hook violation (what you caught yourself about to do)
report_hook_violation(input: {
  taskId: string,
  hookId: string,
  description: string
}) → { logged: boolean }
```

---

## 7. Hub State Machine

### Project-level state machine

```
ingesting → planning → active → complete
                ↓                  ↑
              paused ──────────────┘
                ↓
              failed
```

### Stage-level state machine

```
pending → active → complete
            ↓
          blocked → active (when blocker resolved)
```

### Task-level state machine (most complex)

```
pending
  │
  ▼ (agent calls claim_task)
claimed ──── lock_expired ──→ pending
  │
  ▼ (agent works)
in_progress
  │
  ▼ (agent calls post_evidence)
evidence_posted
  │
  ├── validation_failed ──→ in_progress (agent must fix)
  │
  ▼ (evidence valid, agent calls request_review)
in_review
  │
  ├── rejected ──→ in_progress (agent must fix based on feedback)
  │
  ▼ (reviewer calls post_review with approved=true)
approved ──→ [next task unlocked]
  │
  └── blocked (dependency task not complete)
      ↓
    pending (when dependency resolves)
```

### Stage advancement rules

A stage advances to the next only when:
1. All phases in the current stage are `complete`
2. All exit criteria in the stage definition are met
3. No tasks are in `blocked` or `rejected` state
4. Hub validates evidence index — at least one evidence entry per completed task

### Task routing logic

When a task becomes `pending`, the hub runs task routing:

```typescript
function routeTask(task: Task): Agent | null {
  const required = task.requiredCapabilities;
  const available = getActiveAgents().filter(a => a.currentTaskId === null);

  // Score each available agent
  const scored = available.map(agent => ({
    agent,
    score: calculateScore(agent, required, task)
  }));

  // Score = capability match % + task_success_rate + inverse(current_load)
  return scored.sort((a, b) => b.score - a.score)[0]?.agent ?? null;
}
```

---

## 8. Shared Memory System

The memory system is what makes SpecLaw compound in intelligence over time. Every project
adds to the pool. Agents query it before acting. Good patterns spread.

### Memory types

| Type | Description | Example |
|------|-------------|---------|
| `lesson` | Something learned that changes approach | "Always run migrations before seeders in Laravel" |
| `fix` | A specific fix to a specific problem | "Playwright timeout on WSL: set slowMo: 50" |
| `failure_pattern` | A pattern that reliably causes failure | "Calling $model->save() inside a loop causes N+1" |
| `verified_solution` | A solution confirmed to work | "Use chunk(200) instead of all() for bulk operations" |
| `risk` | Something to watch for | "This Laravel package has a breaking change in v3" |
| `architectural_decision` | A design choice made and why | "Chose encrypted LONGBLOB over filesystem for documents because..." |

### Memory promotion rules

A memory entry is promoted from project-level to global when:
- It's been `upvote_memory`'d 3+ times
- It has been queried and used across 2+ projects
- A human operator manually promotes it via the UI

### Memory query system

Agents query memory using natural language. The hub uses vector similarity
(via SQLite FTS5 + simple embedding cache) to find relevant entries.

```typescript
// Before claiming a task, Claude Code would call:
const memory = await mcp.query_memory({
  query: "Laravel state machine implementation patterns",
  tags: ["laravel", "state-machine"],
  limit: 5
});

// Memory results are injected into the agent's context
// Agent uses them to avoid known mistakes
```

### Auto-promotion to memory

After a task is approved, the hub automatically extracts memory candidates:

```typescript
// After task approval, hub sends this to the ingestion engine:
const prompt = `
  Task: ${task.description}
  Evidence posted: ${evidence.content}
  Review feedback: ${review.feedback}

  Extract any lessons, fixes, or patterns worth remembering.
  Output as JSON array of memory entries.
`;
```

---

## 9. Agent Capability Registry

Every capability has a formal definition. Agents declare which capabilities they have.
The hub uses this for task routing and to decide which agent reviews which task.

### Core capability categories

```typescript
// EXECUTION capabilities
"bash"              // Can run shell commands
"python"            // Can write and run Python
"node"              // Can write and run Node.js
"file_write"        // Can write files to the codebase
"file_read"         // Can read files from the codebase
"git"               // Can run git commands

// TESTING capabilities
"playwright"        // Can run Playwright browser tests
"unit_testing"      // Can write and run unit tests
"api_testing"       // Can test HTTP APIs
"visual_comparison" // Can compare screenshots

// ANALYSIS capabilities
"code_review"       // Can review code for correctness
"security_audit"    // Can review for security issues
"architecture_review" // Can review system design
"performance_analysis" // Can analyse performance

// GENERATION capabilities
"laravel"           // Knows Laravel framework
"react"             // Knows React
"typescript"        // Knows TypeScript
"django"            // Knows Django
"nextjs"            // Knows Next.js
// ... more framework capabilities

// COMMUNICATION capabilities
"report_writing"    // Can write structured reports
"spec_parsing"      // Can parse and interpret specs
```

### Capability verification

When an agent connects and declares `"playwright"`, the hub can verify it:

```typescript
const probeResult = await agent.runTool("bash", {
  command: "npx playwright --version"
});

if (probeResult.exitCode === 0) {
  agent.verifiedCapabilities.push("playwright");
}
```

### Agent registration on connect

```typescript
// Agent calls this via MCP on first connection
register_agent({
  name: "claude-code-session-2",
  provider: "anthropic",
  capabilities: [
    "bash", "file_write", "file_read", "git",
    "playwright", "laravel", "typescript",
    "code_review", "unit_testing"
  ]
})
```

---

## 10. Agent-to-Agent Communication

Agents don't communicate directly. All messages go through the hub. This is intentional —
every message is logged, auditable, and can be replayed.

### Message routing

```
Agent A → send_message(toAgentId: "agent-b", content: "...") → Hub
Hub → routes message → Agent B gets it via get_messages()
Hub → logs to messages table
Hub → pushes to dashboard via WebSocket
```

### Structured action requests

The most powerful form of agent communication:

```typescript
// Agent A (doing backend work) requests Agent B (has Playwright) to verify UI
agent_a.request_agent_action({
  toAgentId: "agent-b-id",
  taskId: "current-task-id",
  action: "visual_verification",
  context: `
    I've rebuilt the checkout flow. Please verify:
    1. The checkout page renders at /checkout
    2. The cart summary shows correct items
    3. The payment form is visible
    Screenshot the result and post as evidence.
  `,
  urgency: "normal"
})

// Agent B receives this via get_messages()
// Agent B does the Playwright verification
// Agent B calls post_evidence() with screenshots
// Hub updates task state
// Agent A is notified
```

### Hub-mediated review assignment

When an agent calls `request_review()`, the hub:

1. Looks at required capabilities for review (e.g. `code_review` + `laravel`)
2. Finds available agents matching those capabilities
3. Prioritises agents not currently working on a task
4. Assigns and notifies via `send_message()` with type `review_request`
5. If no agent available: queues the review request and waits

---

## 11. Evidence and Validation System

Evidence is the contract between an agent claiming completion and SpecLaw accepting it.

### Evidence validation rules

Each task has `evidenceRequired` defined during spec ingestion. Before a task can move
to `in_review`, the hub validates that all required evidence types are present.

```typescript
// Example task evidence requirements (generated by ingestion engine)
task.evidenceRequired = [
  { type: "test_output", mustPass: true },
  { type: "file_diff", description: "Show the migration file created" },
  { type: "command_result", command: "php artisan migrate:status" }
]

// When agent posts evidence, hub checks:
function validateEvidence(task: Task, evidence: Evidence[]): ValidationResult {
  const required = task.evidenceRequired;
  const posted = evidence.filter(e => e.taskId === task.id);

  const missing = required.filter(req =>
    !posted.some(e => e.type === req.type && e.passed)
  );

  return {
    valid: missing.length === 0,
    missing,
    errors: missing.map(m => `Missing required evidence: ${m.type}`)
  };
}
```

### Anti-fake-progress detection

The hub runs a set of detection rules on every evidence submission:

```typescript
const fakePatternsToDetect = [
  {
    pattern: /tests? (pass|passed|passing)/i,
    require: evidence.type === 'test_output' && evidence.passed === true
  },
  {
    pattern: /complete|done|finished/i,
    require: evidence.some(e => e.type === 'file_diff' || e.type === 'command_result')
  },
  {
    pattern: /working|works/i,
    require: evidence.some(e => e.type === 'test_output' || e.type === 'screenshot')
  }
];
```

If an agent posts a text claim without corresponding machine-verifiable evidence,
the hub rejects it with a specific error message.

### Codebase sync validation (optional, v2)

For projects where SpecLaw has read access to the repo:

```typescript
// Hub periodically reads the actual codebase and reconciles
async function reconcileWithCodebase(projectId: string) {
  // Check: are completed tasks reflected in the actual files?
  // Check: do claimed routes actually exist?
  // Check: do claimed migrations actually exist?
  // Flag discrepancies as risks in shared memory
}
```

---

## 12. Web UI — The Dashboard

The dashboard is the human's window into everything happening in SpecLaw.

### Pages and panels

#### 1. Spec Ingestion Page (`/new`)
- Large markdown editor for pasting spec
- "Analyze Spec" button → shows what clarifying questions SpecLaw has
- Q&A interface to answer questions
- "Generate Plan" → shows the full stage/phase/task breakdown for review
- Human can edit/approve/reject any part before finalizing
- "Activate Project" → plan goes live

#### 2. Project Dashboard (`/project/:id`)
- **Header**: project name, status, overall progress bar
- **Stage timeline**: visual track of all stages, current highlighted
- **Live stats**: agents connected, tasks complete, tasks in review, blocked items
- **Active agents panel**: each agent as a card showing name, provider, current task, last heartbeat
- **Activity feed**: real-time stream of task claims, evidence posts, reviews, messages

#### 3. Task Board (`/project/:id/tasks`)
- Kanban view: pending | claimed | in_progress | in_review | approved | blocked
- Each card: task title, assigned agent, required capabilities, evidence count
- Click card → full task detail with all evidence, messages, review history
- Filter by: stage, phase, agent, capability, status

#### 4. Agent Chat (`/project/:id/chat`)
- Full message log of all agent-to-agent and hub-to-agent communication
- Filter by: agent, task, message type
- Human can inject a message to any agent or broadcast to all
- Each message thread shows: sender, receiver, task context, timestamp

#### 5. Memory Browser (`/memory`)
- Searchable list of all memory entries (project + global)
- Filter by: type, tags, project, promoted status
- Each entry shows: use count, source task, source agent, when promoted
- Human can manually promote/demote, edit, or delete entries
- "Add Memory" — manually add a lesson

#### 6. Skills Registry (`/skills`)
- All capabilities and their definitions
- For each: description, probe command, which agents have it (verified vs declared)
- Full SKILL.md content viewer
- Project-specific skills with usage context

#### 7. Evidence Vault (`/project/:id/evidence`)
- All evidence posted across all tasks
- Filter by: task, agent, type, passed/failed
- Screenshot viewer built in
- Diff viewer for file_diff type evidence

#### 8. Hooks and Rules (`/project/:id/hooks`)
- All active hooks for the project
- Shows: scope, trigger, type, rule, how many times it fired
- Hook fire history log

#### 9. Settings (`/settings`)
- MCP connection config generator (copy-paste for Claude Code)
- Agent tokens management
- Project settings
- Memory promotion thresholds

### Real-time WebSocket events

```typescript
// Hub broadcasts these events to all connected dashboard clients
type WSEvent =
  | { type: 'agent_connected', agent: Agent }
  | { type: 'agent_disconnected', agentId: string }
  | { type: 'task_claimed', task: Task, agent: Agent }
  | { type: 'evidence_posted', evidence: Evidence, task: Task }
  | { type: 'review_requested', task: Task, reviewer: Agent }
  | { type: 'task_approved', task: Task }
  | { type: 'task_rejected', task: Task, feedback: string }
  | { type: 'stage_advanced', from: Stage, to: Stage }
  | { type: 'message_sent', message: Message }
  | { type: 'memory_promoted', memory: Memory }
  | { type: 'hook_fired', hook: Hook, taskId: string }
  | { type: 'project_complete', project: Project }
```

---

## 13. Skills and Hooks Registry

### Skills in SpecLaw

Skills are more than capability flags. Each skill has full instructional content —
equivalent to a SKILL.md file — that agents receive when working on a task requiring that skill.

```typescript
// When agent claims a task requiring "playwright":
const skill = await getSkill("playwright");
// Agent receives full instructions:
// - How to install and configure Playwright in this project
// - Common patterns for this project's test setup
// - Known issues and workarounds
// - Examples from past successful evidence posts
```

Skills are generated during spec ingestion based on the tech stack,
and can be manually added or edited via the UI.

### Hooks in SpecLaw

Hooks are enforcement rules that fire at specific points in the task lifecycle.

```typescript
// Example hooks generated for a Laravel project:
[
  {
    scope: 'global',
    trigger: 'before_complete',
    type: 'block',
    rule: 'No hardcoded product/content arrays in views or controllers',
    pattern: '\\$products\\s*=\\s*\\[|\\$categories\\s*=\\s*\\[',
    message: 'Content must come from database seeders, not hardcoded arrays.'
  },
  {
    scope: 'stage',
    scopeId: 'stage-admin-id',
    trigger: 'before_claim',
    type: 'block',
    rule: 'Admin implementation blocked until client portal is complete',
    message: 'The client portal stage must be approved before admin work begins.'
  },
  {
    scope: 'global',
    trigger: 'before_complete',
    type: 'require_evidence',
    rule: 'All UI tasks require a screenshot as evidence',
    pattern: 'frontend|ui|page|component|view',
    message: 'Post a screenshot showing the rendered output before completing.'
  }
]
```

---

## 14. Project File Structure

```
speclaw/
│
├── package.json
├── tsconfig.json
├── drizzle.config.ts
├── .env.example
│
├── src/
│   │
│   ├── index.ts                    ← Entry point (starts hub + MCP + WebSocket)
│   │
│   ├── db/
│   │   ├── schema.ts               ← Drizzle schema (all tables)
│   │   ├── migrations/             ← Generated migrations
│   │   └── client.ts               ← DB connection singleton
│   │
│   ├── hub/
│   │   ├── state-machine.ts        ← Task/stage/phase state transitions
│   │   ├── task-router.ts          ← Capability-aware task assignment
│   │   ├── evidence-validator.ts   ← Evidence validation rules
│   │   ├── hook-engine.ts          ← Hook evaluation at lifecycle points
│   │   ├── memory-engine.ts        ← Memory query, promotion, extraction
│   │   └── codebase-sync.ts        ← Optional repo reconciliation
│   │
│   ├── ingestion/
│   │   ├── engine.ts               ← Main ingestion orchestrator
│   │   ├── parser.ts               ← Raw spec markdown parser
│   │   ├── clarifier.ts            ← Clarifying question generation
│   │   ├── decomposer.ts           ← Stage/phase/task generation
│   │   ├── capability-mapper.ts    ← Maps tasks to required capabilities
│   │   ├── hook-generator.ts       ← Generates project-specific hooks
│   │   ├── memory-seeder.ts        ← Pre-populates memory for tech stack
│   │   └── schema.ts               ← Zod schemas for ingestion output
│   │
│   ├── mcp/
│   │   ├── server.ts               ← MCP server setup (stdio + SSE)
│   │   ├── tools/
│   │   │   ├── project.tools.ts    ← get_project_state, get_available_tasks
│   │   │   ├── task.tools.ts       ← claim_task, post_evidence, request_review
│   │   │   ├── memory.tools.ts     ← query_memory, post_memory, upvote_memory
│   │   │   ├── review.tools.ts     ← get_review_queue, post_review
│   │   │   ├── message.tools.ts    ← send_message, get_messages, request_agent_action
│   │   │   ├── capability.tools.ts ← update_capabilities, get_skills
│   │   │   └── hook.tools.ts       ← check_hooks, report_hook_violation
│   │   ├── auth.ts                 ← Agent token validation
│   │   └── transport/
│   │       ├── stdio.ts            ← stdio MCP transport
│   │       └── sse.ts              ← SSE MCP transport
│   │
│   ├── api/
│   │   ├── server.ts               ← Fastify setup
│   │   ├── routes/
│   │   │   ├── projects.ts         ← CRUD for projects
│   │   │   ├── ingestion.ts        ← POST /ingest, GET /ingest/status
│   │   │   ├── agents.ts           ← Agent management
│   │   │   ├── tasks.ts            ← Task queries
│   │   │   ├── evidence.ts         ← Evidence queries and uploads
│   │   │   ├── memory.ts           ← Memory CRUD
│   │   │   ├── skills.ts           ← Skills registry
│   │   │   └── hooks.ts            ← Hook management
│   │   └── middleware/
│   │       ├── auth.ts
│   │       └── error-handler.ts
│   │
│   ├── websocket/
│   │   ├── server.ts               ← WS server setup
│   │   ├── broadcaster.ts          ← Event broadcasting to dashboard
│   │   └── events.ts               ← Event type definitions
│   │
│   ├── capabilities/
│   │   ├── registry.ts             ← Capability definitions
│   │   ├── verifier.ts             ← Probe and verify capabilities
│   │   └── seed-data.ts            ← Built-in capability definitions
│   │
│   └── shared/
│       ├── types.ts                ← Shared TypeScript types
│       ├── logger.ts               ← Structured logging
│       └── config.ts               ← Environment config
│
├── ui/                             ← React dashboard (Vite)
│   ├── index.html
│   ├── vite.config.ts
│   ├── src/
│   │   ├── main.tsx
│   │   ├── App.tsx
│   │   ├── store/
│   │   │   ├── project.store.ts
│   │   │   ├── agents.store.ts
│   │   │   └── ws.store.ts
│   │   ├── pages/
│   │   │   ├── NewProject.tsx      ← Spec ingestion UI
│   │   │   ├── Dashboard.tsx       ← Project overview
│   │   │   ├── TaskBoard.tsx       ← Kanban task view
│   │   │   ├── AgentChat.tsx       ← Message log + human injection
│   │   │   ├── MemoryBrowser.tsx
│   │   │   ├── EvidenceVault.tsx
│   │   │   ├── SkillsRegistry.tsx
│   │   │   └── Settings.tsx
│   │   ├── components/
│   │   │   ├── AgentCard.tsx
│   │   │   ├── TaskCard.tsx
│   │   │   ├── EvidenceViewer.tsx
│   │   │   ├── MemoryEntry.tsx
│   │   │   ├── ActivityFeed.tsx
│   │   │   ├── StageTimeline.tsx
│   │   │   └── SpecEditor.tsx
│   │   ├── hooks/
│   │   │   └── useWebSocket.ts
│   │   └── lib/
│   │       ├── api.ts
│   │       └── ws.ts
│   └── public/
│
├── data/
│   └── speclaw.db                  ← SQLite database (gitignored)
│
├── evidence/                       ← Evidence file storage (gitignored)
│
└── docs/
    ├── mcp-integration.md          ← How to connect any agent
    ├── api-reference.md
    └── capability-registry.md
```

---

## 15. Build Order

Build SpecLaw in this exact order. Each phase delivers a working slice.

### Phase 1 — Foundation (Week 1)
- Drizzle schema + SQLite setup
- Basic Fastify API with CRUD for projects, stages, phases, tasks
- Capability registry seed data
- Basic WebSocket server with broadcaster

**Milestone:** Can create a project manually via API. No AI yet.

### Phase 2 — MCP Core (Week 2)
- MCP server with stdio transport
- Core tools: `register_agent`, `get_project_state`, `get_available_tasks`
- `claim_task` with lock system
- `post_evidence` with basic validation
- Agent heartbeat tracking

**Milestone:** Claude Code can connect, see tasks, claim one, post evidence.

### Phase 3 — State Machine (Week 2-3)
- Full task state machine with all transitions
- Stage advancement logic with exit criteria
- Task routing (capability-aware)
- Review system: `request_review`, `post_review`
- Hook engine with evaluation at lifecycle points

**Milestone:** A task can go through full lifecycle: pending → claimed → evidence_posted → in_review → approved.

### Phase 4 — Memory System (Week 3)
- Memory table + query endpoint
- `query_memory`, `post_memory`, `upvote_memory` MCP tools
- Auto-extraction after task approval
- Memory promotion rules

**Milestone:** Agents can query and post memory. Lessons persist across sessions.

### Phase 5 — Agent Communication (Week 3-4)
- Full message routing system
- `send_message`, `get_messages`, `request_agent_action`
- Review assignment with capability matching
- SSE transport for remote agents

**Milestone:** Two agents can coordinate. Agent A requests Agent B to do visual verification.

### Phase 6 — Spec Ingestion Engine (Week 4-5)
- Spec parser
- Clarifying question generator
- Stage/phase/task decomposer
- Capability mapper
- Hook generator
- Memory seeder for common tech stacks

**Milestone:** Paste spec.md → full project plan generated. No manual task creation needed.

### Phase 7 — Web UI (Week 5-6)
- Vite + React setup
- WebSocket client
- Project dashboard + agent cards + activity feed
- Task board (kanban)
- Evidence vault with viewer
- Spec ingestion UI

**Milestone:** Full visual dashboard. Humans can watch agents work in real-time.

### Phase 8 — Skills Registry UI + Settings (Week 6)
- Skills registry page with full SKILL.md content viewer
- Hooks management UI
- Memory browser with search + manual promotion
- MCP config generator (copy-paste for Claude Code)
- Agent token management

**Milestone:** SpecLaw is self-contained. Everything manageable from the UI.

---

## 16. API Reference

### REST Endpoints

```
POST   /api/projects                    Create a new project
GET    /api/projects                    List all projects
GET    /api/projects/:id                Get project detail
PATCH  /api/projects/:id                Update project

POST   /api/projects/:id/ingest         Start spec ingestion
GET    /api/projects/:id/ingest/status  Ingestion progress
POST   /api/projects/:id/ingest/answer  Answer clarifying question

GET    /api/projects/:id/stages         List stages
GET    /api/projects/:id/phases         List phases (with filter)
GET    /api/projects/:id/tasks          List tasks (with filter)
GET    /api/tasks/:id                   Get full task detail

GET    /api/agents                      List all agents
GET    /api/agents/:id                  Get agent detail
DELETE /api/agents/:id                  Disconnect agent

GET    /api/projects/:id/evidence       List evidence
POST   /api/projects/:id/evidence       Upload evidence file
GET    /api/evidence/:id                Get evidence detail

GET    /api/memory                      List memory (filter: type, tags, project)
POST   /api/memory                      Create memory entry
PATCH  /api/memory/:id                  Update memory entry
POST   /api/memory/:id/promote          Promote to global
DELETE /api/memory/:id                  Delete memory entry

GET    /api/capabilities                List all capabilities
GET    /api/projects/:id/skills         List project skills
POST   /api/projects/:id/skills         Add skill to project
PATCH  /api/skills/:id                  Update skill content

GET    /api/projects/:id/hooks          List hooks
POST   /api/projects/:id/hooks          Add hook
DELETE /api/hooks/:id                   Remove hook

POST   /api/agents/tokens               Generate agent token
GET    /api/projects/:id/mcp-config     Get Claude Code MCP config snippet
```

### WebSocket endpoint

```
WS /ws  (dashboard connects here)
```

### MCP endpoints

```
STDIO  speclaw mcp stdio              (local Claude Code)
SSE    /mcp/sse                       (remote agents)
```

---

## What's genuinely novel about SpecLaw

1. **The plan is external to the codebase.** No existing multi-agent system stores the
   authoritative plan outside the project. This makes it provider-agnostic and tamper-proof.

2. **Shared memory that compounds.** Not per-session context stuffing. Actual persistent,
   queryable, promotable lessons that every agent on every project benefits from over time.

3. **Enforced peer review in the protocol.** Not a recommendation. Not a prompt instruction.
   A structural state machine gate that no agent can bypass.

4. **Capability-aware routing.** The right task goes to the right agent automatically.
   Not random assignment, not manual.

5. **Provider-agnostic from day one.** Claude Code, GPT-4 CLI, Cursor, a custom Python script —
   if it speaks MCP, it connects. One hub, every tool.

6. **Spec ingestion as the entry point.** One paste. Full plan. No scaffolding, no file
   system setup, no manual task creation. The intelligence is in SpecLaw, not in the repo.
