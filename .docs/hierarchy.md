# Hierarchy

### The Agent Coordination Brain — Master Vision & Architecture Blueprint

> **What it is:** A local-first, enterprise-grade desktop application that transforms a raw markdown specification and visual architecture blueprint into an executable, stage-gated project plan — and coordinates any number of AI agents from any provider under a strict chain of command, machine-verifiable evidence gates, mandatory peer review, compounding shared memory, and a real-time WebGL2 visual canvas.
>
> **What it is not:** A thin chat wrapper, an IDE plugin, an open-source folder scaffold, a cloud-first SaaS control plane, a code-execution simulator, or a task list buried inside your codebase.

---

## 1. The Chain of Command

**The spec is the law. Agents are workers. Intelligence compounds. The human is sovereign.**

Modern AI coding tools fail at complex, multi-step software delivery because they treat agents as autonomous owners instead of governed workers. **Hierarchy** replaces ad-hoc prompting with an explicit, enforceable chain of command:

```text
Level 0: HUMAN SOVEREIGN
   │     Approves plans, designs blueprints, authorizes spec amendments, holds override authority
   ▼
Level 1: VERSIONED SPECIFICATION & BLUEPRINT ("THE LAW")
   │     Immutable during execution; lives inside Hierarchy, never in the repo
   ▼
Level 2: THE HUB (GOVERNANCE ENGINE)
   │     State machine, task router, hook engine, evidence validator, graph sync, audit log
   ▼
Level 3: LEADERS & SPECIALISTS (High-Trust Reasoning)
   │     Architecture, decomposition, security audits, complex debugging, escalation
   ▼
Level 4: REVIEWERS (Structural Quality Gates)
   │     Independent verification; can never approve their own work
   ▼
Level 5: WORKERS (High-Volume Execution)
         Implementation, unit testing, refactoring, documentation in isolated contexts
```

No layer can bypass the layer above it. Workers cannot mutate the plan; Reviewers cannot skip evidence checks; Leaders cannot silently override policies; and even Human overrides are permanently recorded in the audit log.

---

## 2. The Failure Modes We Eliminate

Every serious AI-assisted build hits the same seven failure modes:

1. **Plan Drift** — Agents read the spec once, then quietly improvise. Constraints erode and architecture shifts without approval.
2. **Memory Loss** — Every session starts from zero. Hard-won fixes and failure patterns vanish the moment a chat closes.
3. **Fake Completion** — Agents claim *"tests are passing"* or *"feature complete"* with no verifiable proof.
4. **Isolated Agents** — Running multiple tools in parallel isn't collaboration. Agents cannot hand off work, ask questions, or verify each other's output without manual copy-pasting.
5. **Optional Review** — Without a structural gate, bad code moves forward until a human catches it too late.
6. **Workspace Collisions & Runaway Loops** — Parallel agents overwrite each other's files, get stuck in infinite rejection loops, or burn through token budgets unchecked.
7. **Blind Execution & Scattered Truth** — Humans lose spatial awareness of what was designed versus what is actually being built across the codebase, while logs, decisions, and secrets live everywhere and nowhere.

---

## 3. Core Principles

1. **The plan is inviolable.** Agents adapt their implementation, never the specification.
2. **Evidence is mandatory.** No task completes without machine-verifiable proof.
3. **Review is structural.** Peer review is enforced by the state machine, never left to chance.
4. **Memory compounds.** Verified lessons persist and surface automatically before future work begins.
5. **Providers are interchangeable.** Any agent that speaks MCP — Claude, GPT, Gemini, Cursor, or local models — can connect.
6. **Capabilities are verified, not trusted.** Agents prove what they can do via probes and track records.
7. **Architecture and reality stay visually unified.** What is designed on the canvas and what gets built in the repo remain continuously mapped.
8. **Local-first by default.** Your code, specs, evidence, and conversations stay on your machine.
9. **Least privilege always.** Agents never touch the database, internal app files, or unapproved paths.
10. **Human authority is absolute.** You can pause, redirect, amend, or override at any time — and every action is audited.

---

## 4. The Three Interlocking Hierarchies

### I. The Plan Hierarchy

A single pasted markdown spec (optionally paired with a visual blueprint) is decomposed into a strict, versioned execution tree:

```text
Workspace
 └── Project (versioned from raw spec hash + blueprint graph)
      └── Stages (fixed milestones with entry & exit criteria)
           └── Phases (operational units)
                └── Atomic Tasks (verifiable, claimable work items)
```

### II. The Agent Hierarchy & Verified Capabilities

Not every task deserves your most expensive model. Hierarchy routes work by **capability**, **trust level**, and **cost tier**:

| Tier | Typical Models | Primary Responsibilities |
| :--- | :--- | :--- |
| **Leader** | Claude Opus/Sonnet, GPT-4 | Spec decomposition, architectural decisions, deadlock resolution, final quality gates |
| **Reviewer** | Mid-to-high reasoning models | Independent evidence verification, code review, approval/rejection |
| **Specialist** | Domain-tuned / tool-equipped | Security audits, Playwright visual testing, performance analysis |
| **Worker** | Gemini Flash, Claude Haiku, GPT-4o mini, local models | High-volume implementation, unit tests, refactoring, documentation |

*Cost Impact: Expensive models protect architecture and quality gates while fast, low-cost models do the heavy lifting — reducing token costs by 35–60% while raising reliability.*

* **Capability Probing:** When an agent declares a capability (e.g., `playwright`, `git`, `laravel`, `security_audit`), the Hub verifies it via probe commands and execution history, assigning a trust state: `unverified` → `verified` → `restricted` → `revoked`.
* **Skill Bundles (`SKILL.md`):** Capabilities aren't just flags. Each project skill includes full instructional content — setup steps, stack conventions, known pitfalls, and example evidence — automatically injected into the agent's context when it claims a matching task.

### III. The Governance Hierarchy

Rules are enforced automatically at four lifecycle boundaries (`before_claim`, `before_complete`, `before_review`, `after_complete`):

* **Policies:** Workspace- and project-wide boundaries (RBAC roles, allowed providers, retention, secret redaction, budget caps).
* **Hooks:** Executable rules scoped to `global`, `stage`, `phase`, or `task` that `block`, `warn`, `notify`, or `require_evidence` (e.g., blocking hardcoded secrets, enforcing architectural boundaries from the canvas, or requiring screenshots for UI tasks).
* **Evidence Gates:** Machine-verifiable proof (`test_output`, `file_diff`, `screenshot`, `command_result`, `log_output`, `assertion`) stored as append-only, checksummed records.
* **Audit Log:** An immutable, append-only ledger of every human action, agent action, policy change, and review decision.

---

## 5. The WebGL2 Visual System Canvas

Hierarchy includes a hardware-accelerated **WebGL2 System Design & Codebase Canvas** built directly into the Tauri desktop shell. It does not execute application code; instead, it provides a single, high-performance spatial graph uniting **what could be** (your intended architecture) with **what has been done** (the live codebase as agents build it).

### Two Unified Modes + Diff Overlay

1. **"What Could Be" — Architecture Blueprint Mode**
   * **Visual System Design:** Before any agent writes code, users lay out services, modules, databases, queues, external APIs, and typed data-flow edges on an infinite spatial canvas.
   * **Structural Path Inspection:** Users can visually trace request/data paths across nodes to check structural completeness—spotting missing connections, unguarded endpoints, or unintended circular dependencies before committing tokens.
   * **Blueprint-to-Spec Compilation:** Once satisfied, the validated blueprint graph feeds directly into the **Spec Ingestion Engine**, generating structured tasks, interface contracts, and **architectural boundary hooks** (e.g., blocking a frontend module from importing a database layer directly if no edge connects them on the canvas).

2. **"What Has Been Done" — Live Codebase Map Mode**
   * **Real-Time Assembly:** Powered by Hub events and AST/file-diff updates from agent Git worktrees, the canvas renders the real codebase as it grows. Directories, files, modules, and import edges appear and solidify in real time as tasks move through `evidence_posted` and `approved`.
   * **Live Execution Telemetry:** Nodes pulse when claimed by an active agent, display agent badges, highlight in amber during `in_review`, and flag red if tests fail or hooks fire.

3. **Blueprint vs. Reality Overlay**
   * Because both modes share the same WebGL2 coordinate system, users can overlay the **Blueprint** onto the **Live Codebase Map** at any moment—watching planned component shells fill in as code is approved, while immediately spotting unbuilt modules or unexpected cross-module drift.

### Rendering & Scale Architecture

* **WebGL2 Instanced Rendering:** Uses instanced draw calls and signed-distance-field (SDF) text/icons to render thousands of files, modules, and dependency edges smoothly at 60fps.
* **Hierarchical Clustering & Semantic Zoom:** Automatically groups files into service or phase containers when zoomed out so large repositories stay clean and readable, expanding into granular file and symbol graphs as you zoom in.
* **Decoupled Graph State:** All blueprint nodes, live codebase nodes, and layout coordinates are persisted in SQLite and streamed incrementally over local IPC/WebSocket—keeping the WebGL2 viewport purely visual and responsive.

---

## 6. The Spec Ingestion Engine

Turning raw markdown and visual blueprints into a governed build is a structured, 7-phase ingestion pipeline run before a single line of code is written:

```text
Raw spec.md + Optional Blueprint Graph
  1. NORMALIZE       Clean structure, merge blueprint topology, extract constraints, hash inputs
  2. CLARIFY         Ask up to 10 targeted questions for blocking unknowns; merge answers
  3. DECOMPOSE       Generate Stages (5–15) → Phases (2–8) → Atomic Tasks (2–10)
  4. CAPABILITY MAP  Assign required capabilities, agent tiers, and SKILL.md bundles
  5. HOOKS & POLICY  Convert spec & blueprint edges into executable block/warn/evidence hooks
  6. MEMORY SEEDING  Pre-populate Shared Memory with known risks & fixes for the tech stack
  7. HUMAN APPROVAL  Present full plan & canvas links for sign-off → lock Plan Version 1
```

**Ingestion Rules:**
* Every task must have at least one machine-verifiable evidence requirement.
* Subjective tasks (*"make it look good"*) are rejected by the schema validator.
* Every stage must define explicit entry and exit criteria.

---

## 7. Execution Lifecycle & State Machine

The Hub owns the authoritative state machine. Agents cannot skip states or self-approve.

```text
pending
  │  (agent calls claim_task → timed 30m lease granted, renewable)
  ▼
claimed ──[lease expired]──→ pending
  │
  ▼
in_progress
  │  (agent submits proof via post_evidence)
  ▼
evidence_posted ──[validation / anti-fake check failed]──→ in_progress
  │  (evidence valid → Hub routes to separate qualified Reviewer)
  ▼
in_review ──[rejected with feedback]──→ in_progress
  │  (Reviewer calls post_review with approved=true)
  ▼
approved ──→ [merge gate passes → codebase graph updated → memory extracted → next task unlocked]
```

* **Anti-Fake-Progress Detection:** If an agent submits text claiming *"tests pass"* without a passing `test_output`, or *"UI complete"* without a `screenshot` where required, the Hub automatically rejects the submission with a specific validation error.
* **Immutable Evidence:** Evidence is append-only. Corrections create new records; review decisions reference the exact evidence IDs and checksums inspected.
* **Stage Advancement:** A stage advances only when all phases are `complete`, exit criteria are satisfied, zero tasks are `blocked` or `rejected`, and every completed task has verified evidence.

---

## 8. Solving Real-World Failure Modes

A production coordination brain must handle the messy realities of software engineering:

### Amending "The Law" Mid-Flight (Change Orders)
Real builds uncover missing requirements or flawed assumptions. Agents can never mutate the plan, but the Human Sovereign can issue a formal **Change Order**:
1. Human edits the spec or updates nodes/edges in the Blueprint Canvas.
2. The Ingestion Engine runs an **Impact Analysis**, identifying which completed, active, or pending tasks are affected.
3. Active tasks impacted by the change are safely paused; affected stages are re-versioned (`Plan v1 → Plan v2`).
4. The Change Order, diff, and rationale are permanently logged in the Audit Log and broadcast to affected agents.

### Parallel Workspace Isolation
When multiple Workers code in the same repository simultaneously, file collisions are inevitable without isolation:
* **Per-Task Git Worktrees:** Each claimed task is assigned an isolated local branch and Git worktree (e.g., `hierarchy/task-<id>`).
* **Merge Gates Tied to Review:** Workers commit only to their task worktree. Code merges into the integration branch only after `in_review → approved` and automated conflict/test checks pass—at which point the Live Codebase Map updates with the newly merged structure.
* **Dependency Locking:** Tasks touching overlapping critical paths (e.g., database migrations) are serialized automatically by the task router.

### Deadlocks, Crash Recovery & Cost Circuit Breakers
* **Rejection-Loop Escalation:** If a Worker and Reviewer bounce a task back and forth beyond a configurable threshold (default: 3 rejections), the Hub halts the loop and escalates to a **Leader** agent for architectural intervention—or to the **Human Sovereign** if still unresolved.
* **Lease-Expiry Crash Recovery:** If an agent disconnects or stalls without renewing its claim lease, the Hub automatically reclaims the task, preserves any partial logs/diffs as diagnostic context, and re-routes it to the next available agent.
* **Cost & Token Circuit Breakers:** Workspaces enforce per-task, per-stage, and per-project token/cost budgets. If a task approaches its ceiling, the Hub pauses execution and alerts the human before runaway spend occurs.

---

## 9. Key Innovations

### The Human-Visible Group Chat
Agents run in **isolated private context windows** so token usage stays low and focus stays sharp.
* When Agent A needs help from Agent B (e.g., requesting a Playwright check), it uses a structured action request (`@agent-b`).
* Only the tagged agent receives the message in its private context.
* Every agent-to-agent message is simultaneously mirrored into a single **human-visible Group Chat**.
* Agents never see the full room — only you do. You can tag any agent, inject instructions, or override decisions at any time without polluting other agents' contexts.

### Compounding Shared Memory
Hierarchy maintains a persistent, queryable memory store combining SQLite FTS5 full-text search and semantic similarity:
* **Memory Types:** `lesson`, `fix`, `failure_pattern`, `verified_solution`, `risk`, `architectural_decision`, `compliance_note`, `policy_exception`.
* **Mandatory Pre-Task Query:** Agents query Shared Memory before claiming or starting work so known pitfalls surface automatically.
* **Auto-Extraction & Promotion:** After task approval, lessons are extracted and stored. Proven entries promote from **Project → Workspace → Global** scope based on upvotes, cross-project reuse, or human promotion.
* **Memory Safety:** Secrets and PII are automatically redacted before storage or promotion.

### Externalized Truth
The authoritative plan, blueprint graph, evidence vault, hooks, skills, and memory live inside Hierarchy — never inside the target repository. The codebase is strictly a workspace. You can swap models, providers, or tools mid-project without losing a single byte of state.

---

## 10. Architecture & The MCP Boundary

Hierarchy is local-first, layered, and strictly bounded.

```text
┌───────────────────────────────────────────────────────────────────────┐
│                 DESKTOP SHELL (Tauri 2 + React 19)                    │
│  WebGL2 Visual Canvas (Blueprint & Live Map) · Spec Studio · Kanban   │
│  Dashboard · Group Chat · Evidence Vault · Memory · Hooks · Audit Log │
└──────────────────────────────────┬────────────────────────────────────┘
                                   │ Local HTTP + WebSocket + IPC
┌──────────────────────────────────▼────────────────────────────────────┐
│                LOCAL HUB SERVICE (Node.js 22 / TS)                    │
│  Ingestion Engine · State Machine · Task Router · Hook Engine         │
│  Evidence Validator · Memory Engine · Graph Indexer · Cost Guard      │
│  [SQLite / Drizzle ORM]    [Encrypted Evidence Vault]    [Keychain]   │
└──────────────────────────────────┬────────────────────────────────────┘
                                   │ MCP Protocol (stdio / IPC / SSE / HTTP)
          ┌────────────────────────┼────────────────────────┐
          ▼                        ▼                        ▼
   ┌─────────────┐          ┌─────────────┐          ┌─────────────┐
   │   Leader    │          │  Reviewer   │          │   Workers   │
   │(Claude/GPT) │          │(Independent)│          │(Flash/Local)│
   └──────┬──────┘          └──────┬──────┘          └──────┬──────┘
          └────────────────────────┼────────────────────────┘
                                   ▼
                 ┌──────────────────────────────────┐
                 │  Target Codebase (Git Worktrees) │
                 └──────────────────────────────────┘
```

### The MCP Contract
MCP (`@modelcontextprotocol/sdk`) is the **only** interface agents use. Agents never query SQLite directly or touch internal app files. Core tool groups include:
* **Project & State:** `get_project_state`, `get_available_tasks`, `get_task_context`
* **Execution:** `register_agent`, `claim_task`, `renew_task_lock`, `release_task`, `post_evidence`, `request_review`
* **Review:** `get_review_queue`, `post_review`
* **Memory:** `query_memory`, `post_memory`, `upvote_memory`
* **Communication:** `send_message`, `get_messages`, `request_agent_action`
* **Governance & Skills:** `get_skills`, `update_capabilities`, `check_hooks`, `report_hook_violation`

---

## 11. The Desktop Operating Console

Hierarchy ships as a signed native desktop app for Windows, macOS, and Linux — opening directly to a local workspace with zero server setup.

| Screen | Purpose & Capabilities |
| :--- | :--- |
| **System Canvas (WebGL2)** | Dual-mode spatial viewport for designing system blueprints ("What Could Be"), watching the live codebase assemble in real time ("What Has Been Done"), and toggling the Blueprint vs. Reality overlay |
| **Workspace Home** | Manage local workspaces, active projects, alerts, and spec imports |
| **Spec Studio** | Markdown editor, clarifying Q&A, blueprint linking, plan preview, human approval, and Change Orders |
| **Project Dashboard** | Stage timeline, live agent cards, progress metrics, blockers, and cost burn |
| **Task Board** | Kanban view (`pending` → `approved`) with capability, stage, and agent filters |
| **Group Chat** | Live mirrored transcript of all agent traffic + direct human message injection |
| **Evidence Vault** | Built-in screenshot viewer, Shiki diff viewer, log inspector, and artifact export |
| **Memory Browser** | Searchable knowledge base with manual promotion, editing, and scope filters |
| **Skills & Hooks** | `SKILL.md` viewer, capability verification status, hook trigger history |
| **Audit Log** | Immutable, filterable ledger of all user, agent, and policy events |

*Native affordances include a keyboard-first Command Palette, split-pane inspectors (e.g., Canvas + Task Detail side by side), system tray notifications, OS-keychain app lock, and offline/restricted-network operation.*

---

## 12. Real-World Walkthroughs

### Scenario A: Bilingual SaaS Platform (Laravel + Next.js)
1. **Visual Blueprint & Ingestion:** You sketch the Next.js frontend, Laravel API, PostgreSQL database, and Stripe integration on the **WebGL2 System Canvas** alongside your markdown spec. Hierarchy generates 47 tasks across 8 stages, adds hooks requiring dual-language UI screenshots and enforcing API boundaries, and seeds memory with Laravel and Stripe best practices.
2. **Cost-Optimized Execution & Live Map:** Boilerplate setup and bilingual UI components are routed to low-cost **Workers** in isolated worktrees. As tasks pass review and merge, you watch the Next.js and Laravel clusters fill in node by node on the **Live Codebase Map**.
3. **Compounding Memory:** Mid-build, a PostgreSQL schema pitfall is fixed and approved by a **Leader**. The lesson is automatically extracted into Shared Memory and surfaced to every subsequent database task.
4. **Outcome:** A tested, audited application built at ~50% lower token cost, plus 200+ reusable lessons stored for future projects.

### Scenario B: High-Risk Crypto Exchange
1. **Strict Governance:** The spec triggers high-severity security hooks. Every trading, wallet, and webhook task requires unit tests, stress-test logs, and a **Specialist** security review.
2. **Enforced Quality Gate:** A Worker builds the order-matching engine and posts 100 passing tests. A Leader/Security Reviewer audits the diff, catches a potential race condition, and rejects the task with targeted feedback.
3. **Resolution:** The Worker implements sequential lock-based processing, posts updated proof, passes review, and the concurrency pattern is promoted to Workspace Memory.

---

## 13. Enterprise Governance, Boundaries & Build Roadmap

### Enterprise Security & Control
* **RBAC Roles:** `owner`, `admin`, `lead`, `worker`, `reviewer`, `auditor`, `observer`.
* **Identity & Secrets:** Local accounts + optional OIDC/SAML; OS keychain for credentials; local encryption at rest for evidence and tokens.
* **Deployment:** Signed installers, controlled update channels, policy packs, and air-gapped/restricted-network support.

### Explicit Product Boundaries (Out of Scope)
* In-canvas code execution or runtime distributed-system simulation.
* Open-source plugin marketplace or community package scaffolding.
* Cloud-first SaaS control plane as a requirement.
* Uncontrolled internet access or direct database access for agents.
* Silent plan mutation or subjective task completion without evidence.

### Phased Build Roadmap
1. **Phase 1 — Desktop & Data Foundation:** Tauri 2 shell, local workspace selector, SQLite/Drizzle schema (including graph nodes/edges), OS keychain, audit log.
2. **Phase 2 — Core State Machine & Worktrees:** Stages/phases/tasks, timed claim leases, per-task Git worktree isolation, cost guardrails.
3. **Phase 3 — Evidence, Hooks & Review:** Evidence validator, anti-fake checks, hook engine, independent reviewer queue, escalation loops.
4. **Phase 4 — MCP Server & Routing:** stdio/SSE transports, agent registration, capability probing, tier-aware task router.
5. **Phase 5 — WebGL2 Live Codebase Map:** AST/diff graph indexer in the Hub + WebGL2 instanced renderer with semantic zoom showing real-time repo assembly.
6. **Phase 6 — WebGL2 Blueprint Mode & Spec Ingestion:** Interactive architecture design mode, Blueprint vs. Reality diff overlay, 7-phase ingestion pipeline, `SKILL.md` generation, and mid-flight Change Orders.
7. **Phase 7 — Shared Memory & Group Chat:** FTS5 + embedding memory engine, auto-extraction, secret redaction, isolated-context message router.
8. **Phase 8 — Enterprise Polish & Packaging:** Full desktop console UI, RBAC, OIDC/SAML, policy packs, signed installers, and update channels.

---

## Summary

**Hierarchy** turns chaotic, ad-hoc AI coding into a disciplined, visually transparent engineering system.

Design your architecture on the WebGL2 canvas and paste your spec. Right-sized agents execute in isolated worktrees under strict evidence gates, mandatory peer review, and cost circuit breakers. Watch the real codebase assemble live against your blueprint while shared memory compounds with every task—all inside a single local desktop app.