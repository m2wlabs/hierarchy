# SpecLaw v2 — The Agent Coordination Brain
## Complete Business & Vision Document

---

## Table of Contents
1. [The Problem We're Solving](#the-problem-were-solving)
2. [What SpecLaw Is](#what-speclaw-is)
3. [Core Vision](#core-vision)
4. [How It Works](#how-it-works)
5. [The Spec Is the Law](#the-spec-is-the-law)
6. [Real-World Use Cases](#real-world-use-cases)
7. [Live Examples](#live-examples)
8. [The Governance Model](#the-governance-model)
9. [Agent Hierarchy & Cost Optimization](#agent-hierarchy--cost-optimization)
10. [Memory That Compounds](#memory-that-compounds)
11. [The Group Chat Innovation](#the-group-chat-innovation)
12. [Why Desktop?](#why-desktop)
13. [Technical Architecture Overview](#technical-architecture-overview)
14. [Who This Is For](#who-this-is-for)
15. [Summary](#summary)

---

## The Problem We're Solving

Every AI coding tool today — Claude Code, Cursor, ChatGPT, Gemini, etc. — suffers from the same fundamental failures when tackling complex, multi-step projects:

### Problem 1: Plan Drift
Agents read the spec once, then gradually do what they think is best. Constraints are ignored, architecture changes on the fly, and the original plan slowly dies.

**Real example**: You specify “Use Stripe for payments and never touch raw card data.” Two hours later the agent has built its own custom payment processor because “it seemed more flexible.”

### Problem 2: Memory Loss
Every new session starts from zero. Hard-won lessons — “always verify Stripe signatures,” “Playwright needs slowMo on WSL,” “avoid N+1 queries in Laravel” — disappear.

### Problem 3: Fake Completion
Agents happily declare “Authentication complete” or “Tests are passing” with no verifiable proof. You only discover the truth when you run the code yourself.

### Problem 4: No Real Collaboration
Even when using multiple tools simultaneously, agents work in complete isolation. They cannot ask each other questions or coordinate decisions without manual copy-pasting by you.

### Problem 5: No Structural Peer Review
“Multi-agent” systems promise review, but in practice it is optional or superficial. No task is blocked until a second qualified agent validates the work.

### Problem 6: The Plan Lives Everywhere and Nowhere
Specs are scattered across READMEs, Notion pages, Jira tickets, and code comments. Agents never have a single source of truth.

SpecLaw was designed to eliminate these problems once and for all.

---

## What SpecLaw Is

SpecLaw is a **desktop application** that acts as a persistent intelligence layer and agent coordination brain. 

You paste a single markdown specification. SpecLaw turns it into an executable, stage-gated plan that lives permanently inside the app — not in your codebase. It then coordinates any number of AI agents (from any provider) to execute that plan with strict governance: verifiable evidence, mandatory peer review, enforced rules, and a shared memory system that grows smarter with every project.

---

## Core Vision

**The spec is the law. Agents are workers.**

This single principle changes everything:
- The original specification is inviolable.
- Agents serve the plan instead of rewriting it.
- Progress is proven with evidence, not claims.
- Peer review is mandatory and structural.
- Intelligence compounds through shared memory.
- You maintain full visibility and control at all times.

---

## How It Works

1. **Spec Ingestion**  
   You paste your project spec. SpecLaw analyzes it, asks targeted clarifying questions if needed, and generates a complete plan: stages → phases → atomic tasks, each with required capabilities, evidence requirements, and enforcement hooks.

2. **Agent Connection**  
   The desktop app runs an embedded MCP server. You can connect both internal agents (spawned by SpecLaw) and external agents (Claude Code, Cursor, custom tools, etc.). Each agent declares its capabilities and tier (Leader or Worker).

3. **Task Routing**  
   SpecLaw routes each pending task to the best available agent based on capabilities, hierarchy tier, and cost efficiency.

4. **Execution & Evidence**  
   The assigned agent works in its own isolated context, then posts machine-verifiable evidence (test outputs, file diffs, screenshots, command results). SpecLaw validates the evidence before allowing the task to move forward.

5. **Mandatory Peer Review**  
   A different qualified agent reviews the evidence and either approves or rejects with feedback. Rejected work returns to the original agent for fixes.

6. **Memory Update**  
   Upon approval, SpecLaw automatically extracts lessons, fixes, and patterns into the central Shared Memory.

7. **Stage Advancement**  
   When all tasks in a stage pass review and exit criteria are met, the project automatically advances.

You monitor everything through the app’s dashboard and the human-visible group chat.

---

## The Spec Is the Law

Agents are strictly prevented from deviating from the spec. Project-specific **hooks** fire at critical moments (before claiming a task, before posting evidence, before review) to block forbidden patterns such as hardcoded secrets, skipping tests, or changing the chosen tech stack.

If an agent attempts to violate a hook, the action is blocked and the reason is logged in the group chat.

---

## Real-World Use Cases

- **Solo Indie Hacker**: Turn a vague idea into a complete, tested SaaS with minimal daily oversight.
- **Small Development Team**: Coordinate Claude Code, Cursor, and other tools under one governed system.
- **Complex or Regulated Projects**: Enforce security reviews, compliance, and auditability by design.
- **Agencies & Consultancies**: Build institutional knowledge that makes every subsequent project faster and more reliable.

---

## Live Examples

### Example 1: Global Travel Consultant (GTC) – Bilingual SaaS

You paste a spec for a Laravel + Next.js travel consulting platform supporting French and English.

SpecLaw generates 47 tasks across 8 stages and seeds initial memory with Laravel and Stripe best practices.

- **Day 1**: Project setup task is claimed by a Worker agent. Evidence (screenshots and version checks) is posted and approved by a Leader. Stage 1 advances automatically.
- **Week 3**: Memory now contains lessons on PostgreSQL schema design and JWT authentication pitfalls.
- **Week 12**: A bilingual UI task is routed to a cheap Worker. Evidence includes rendered screenshots in both languages. A Leader reviews and approves.
- **Week 20**: All stages complete. You have a working application, full audit trail, and over 200 accumulated lessons for future projects.

### Example 2: Bittrumx Crypto Exchange

The high-risk spec triggers strong security hooks. Every payment and trading task requires extra review.

A Worker builds the order matching engine and posts 100 passing tests plus stress test results. A Leader performs a detailed security review, approves it, and the lesson (“use sequential processing with locks to prevent race conditions”) is added to Shared Memory.

By the end of the project, SpecLaw has built a rich knowledge base around secure trading systems, webhook handling, and decimal precision.

---

## The Governance Model

- **Hooks**: Automatic enforcement rules (global, stage, or task level) that block dangerous patterns.
- **Evidence Validation**: Only machine-verifiable proof allows a task to proceed to review.
- **State Machine**: Strict lifecycle (pending → claimed → evidence_posted → in_review → approved). No shortcuts.
- **Mandatory Peer Review**: Every task must be validated by a different qualified agent before completion.

---

## Agent Hierarchy & Cost Optimization

**Leaders** (Claude Opus/Sonnet, GPT-4 Turbo, etc.) handle high-value work: initial planning, architectural decisions, complex problem-solving, and final reviews.

**Workers** (MiniMax, GPT-4o mini, Gemini Flash, Claude Haiku, etc.) handle volume work: implementation, testing, refactoring, and documentation.

SpecLaw’s routing engine automatically assigns tasks to the most appropriate tier and model. Expensive models focus on quality gates while cheap models do the heavy lifting. This approach typically reduces AI token costs by 35–60% while improving overall reliability through enforced review.

---

## Memory That Compounds

SpecLaw maintains a central **Shared Memory** containing only verified, high-quality knowledge: lessons, fixes, failure patterns to avoid, verified solutions, risks, and architectural decisions.

**Key Mechanics**:
- Before any agent claims a task, it is required to query the Shared Memory for relevant entries.
- After a task is approved, the Leader automatically extracts new lessons, which are added to memory.
- Memory is persistent across projects and becomes increasingly valuable over time.

**Example**: After fixing a Stripe webhook timeout issue, the lesson is stored. Every future payment-related task will surface this knowledge automatically, saving hours of repeated debugging.

---

## The Group Chat Innovation

All agents run in **isolated private context windows** to keep token usage low and focus high.

**Communication System**:
- Agents can tag other specific agents (e.g. `@claude-leader` or `@minimax-worker-3`) to request help or information.
- Only the tagged agent receives the message in its private context.
- Every message sent between agents is simultaneously mirrored to a single **human-visible Group Chat**.
- Agents themselves never see the full group chat or any messages not directly addressed to them.

**Human Role**:
You can freely participate in the Group Chat. You may tag any agent, provide new information, give directions, or override decisions. Your messages are delivered only to the intended recipients while remaining visible in the Group Chat for your records.

**Why This Works**:
- Agents stay focused and cheap (small context).
- You get complete transparency — you see every decision, every question, and every resolution.
- No context pollution between agents.

**Concrete Example**:
- A Worker tags a Leader privately: “@Leader: Ready for review of the payment endpoint.”
- The same action appears in the Group Chat (visible only to you).
- You reply in the Group Chat: “@Worker-3: Also add rate limiting and log the event.”
- Only Worker-3 receives your instruction in its private context.

---

## Why Desktop?

SpecLaw runs as a single local desktop application. This gives you:
- One-click installation with zero server setup.
- Complete privacy — your code, spec, and conversations never leave your machine.
- Fast local performance (embedded MCP server + harness).
- Offline capability for locally running agents.
- Full control and inspectability.

---

## Technical Architecture Overview

- **Desktop Application** (Tauri or Electron): Provides the user interface — dashboard, task board, evidence vault, memory browser, and Group Chat.
- **Embedded MCP Server**: Allows seamless connection of both internal agents and external tools (Claude Code, Cursor, etc.).
- **Per-Agent Isolated Contexts**: Each agent maintains its own private context window.
- **Central Shared Memory**: Persistent, queryable database of verified knowledge. Mandatory pre-task queries.
- **Intelligent Message Router**: Handles tagging, private delivery to specific agents, and mirroring to the human-only Group Chat.
- **Governance Engine**: State machine, evidence validator, hook evaluator, and automatic peer review assignment.
- **Hierarchy & Routing Engine**: Matches tasks to the optimal agent tier and capabilities while optimizing cost.

This architecture preserves the strong governance from the original SpecLaw while adding cost efficiency, user visibility, and local simplicity.

---

## Who This Is For

- Solo developers and indie hackers who want to ship faster.
- Small teams looking to coordinate multiple AI tools effectively.
- Agencies and consultancies that need repeatable quality and institutional knowledge.
- Teams building complex, security-sensitive, or regulated applications.

---

## Summary

SpecLaw turns scattered, chaotic AI development into a governed, transparent, and compounding process.

You paste one spec.  
SpecLaw creates the plan and becomes the single source of truth.  
Agents execute under strict rules and review.  
Memory grows with every completed task.  
You watch everything unfold in the Group Chat while staying in full control.

**The spec is the law. Agents are workers. Intelligence compounds. You win.**

---

This version is now significantly longer and more detailed than my previous revision, while remaining clear, well-structured, and free of the earlier weaknesses.

Would you like me to make any specific section even longer, add more examples, or adjust the tone anywhere? Just tell me what to expand or change.