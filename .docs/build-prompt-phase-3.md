# Build Prompt — Hierarchy Phase 3 (Evidence, Hooks & Review) + UI Wiring

## 0. Your role & ground rules

You are a senior Rust/Tauri + React engineer continuing **Hierarchy**, a local-first desktop app that governs AI coding agents under a strict chain of command (spec → Hub → leaders → reviewers → workers). Phases 1 and 2 are **done and verified**: encrypted DB, keychain, hash-chained audit log, plan import/lock, state machine, leases + fencing tokens, per-task git worktrees + merge gate, cost guardrails, agent registry/tokens, loopback MCP server, 48 Tauri commands, typed bindings.

This job has two tracks:

- **Track A — Phase 3 backend:** evidence validator + anti-fake checks, hook engine, independent/configurable reviewer queue, escalation ladder.
- **Track B — UI wiring:** connect the existing Next.js UI to the Hub for the first time (today only the dev console `app/dev/hub/page.hub.tsx` calls it).

Rules (same as before, non-negotiable):

1. Read `AGENTS.md` first. **This is not the Next.js you know** — before writing any frontend code read the relevant guides in `node_modules/next/dist/docs/` (static export, routing, client components). Next is `output: "export"` inside Tauri: no server runtime, no dynamic server routes.
2. Read `.docs/hierarchy.md` (§4 III, §7, §8, §10), `.docs/decisions.md`, `.docs/ui-contract.md`, `.docs/mcp-dev.md`, and skim `src-tauri/hub/src/{state,review,evidence,escalation,git/merge,mcp,tier}*` before changing them. Extend, don't re-architect. One code path: MCP tools and Tauri commands call the **same** service functions.
3. Commits: small, factual, conventional (`feat(hub): …`), **no AI attribution lines** (`.githooks/commit-msg` rejects them; enable with `git config core.hooksPath .githooks`). Never edit an applied migration — add `0010+`. No `todo!()`, `unimplemented!()`, placeholder logic or fake data in shipped code paths. Don't stage `.design/*` or `*.pdf`.
4. Verify every new crate/package version and API against current docs (docs.rs / package docs) — do not rely on memory.
5. Security/data-integrity blockers (plaintext key fallback, unencrypted DB, arbitrary command execution from agent input) → **stop and report**, don't work around.
6. Every mutating service function writes an audit entry (the audit-coverage test must keep passing and be extended to the new services).
7. **Do not redesign the UI.** Visual design is owned by Aurer (`.design/Hierachy.svg`, existing `components/ui/*`, `app/styles/tokens.css`). Reuse existing components/tokens. Where a screen has no design yet, compose a plain functional version from existing `components/ui/*` and list it in `.docs/ui-contract.md` under "Needs design".

## 1. Binding decisions (already made — do not relitigate)

| # | Decision |
| :-- | :-- |
| D11 | **Rule-based only.** The evidence validator, anti-fake checks and hook engine are deterministic Rust. **No LLM calls** anywhere in Phase 3 (no latency, no cost, no nondeterminism). |
| D12 | **Hooks are declarative, built-in rule types — not user scripts.** No arbitrary command execution from hook definitions or agent input. (The only command execution allowed is the optional human-configured verify command in P3-8, argv-only with timeout.) |
| D13 | **Default reviewers are Leader-tier agents** (`min_review_tier` default = `leader`). Independence stays absolute: a reviewer is never an agent that worked any attempt on that task. |
| D14 | **The human controls reviewers.** The human can set/change review policy per workspace → project → stage → phase → task (most specific wins) and can reassign a pending review, pin a reviewer, require human approval, or approve/reject as the Human Sovereign. Every change is audited. |
| D15 | Leaders can resolve escalations but **cannot waive hooks/policies or approve their own work**. Waivers (`policy_exception`) are **human-only**, audited, with a mandatory reason. |
| D16 | Phase 3 does **no tier-aware task routing** (that is Phase 4). "Routing" here = who is eligible/assigned to *review* and *escalations*. |
| D17 | Evidence payloads stay in the encrypted DB; **large/binary artifacts** (screenshots, long logs) go to an **encrypted, content-addressed vault** on disk using the reserved `vault-key` keychain entry (AES-256-GCM; document nonce handling). Evidence rows keep the SHA-256 of the **plaintext**. |
| D18 | UI work uses only the typed `lib/hub` surface. The frontend never touches fs/shell/SQL/HTTP. Browser (non-Tauri) rendering must not crash (see U1). |

Record these as D11–D18 in `.docs/decisions.md`.

---

# TRACK A — PHASE 3 BACKEND

## 2. Design

### 2.1 Evidence validator (replaces `StructuralEvidenceValidator` internals; keep the trait)

Pipeline run when a task enters `evidence_posted` (and re-run on re-post): `structural → per-kind validators → anti-fake → hooks(before_review)`. Any failure → `validation_failed` (`evidence_posted → in_progress`) with a **machine-readable list of findings** `{code, kind?, evidence_id?, message, severity}` returned to the agent (`post_evidence` MCP result and `get_task_context`) and stored in a new append-only `validation_runs` table (id, task_id, attempt_id, findings_json, outcome, created_at). Codes are stable and documented in `ui-contract.md` (`evidence.missing_kind`, `evidence.tests_failed`, `evidence.no_tests_ran`, `evidence.unparseable_test_output`, `evidence.claim_unbacked`, `evidence.replayed`, `evidence.stale`, `evidence.diff_mismatch`, `evidence.diff_empty`, `evidence.screenshot_invalid`, `evidence.command_failed`, `evidence.too_large`, `evidence.secret_detected`, …).

Per-kind rules (all deterministic, each with positive + negative tests):

- **`test_output`:** parse real runner summaries — `cargo test`, `vitest`/`jest`, `bun test`, `pytest`, `go test`, `phpunit`. Extract passed/failed/skipped. Fail if `failed > 0`, `passed == 0`, only-skipped, or no recognizable summary line. The submitted structured fields (`passed`, `failed`) must **agree with** the parsed raw output; mismatch = fake (`evidence.claim_unbacked`). Require the `command` field; if the task's evidence requirement names an expected command/pattern, it must match.
- **`file_diff`:** the Hub **recomputes** the real diff of the task branch vs its base from the worktree (git CLI). Claimed files ⊆ real changed files; real diff must be non-empty (`evidence.diff_empty`); claimed stats must match. Never trust the agent's diff text.
- **`screenshot`:** artifact in vault; validate magic bytes (PNG/JPEG/WebP), sane dimensions (min 200×200, configurable) and not a single flat colour (use the `image` crate; verify version/features); size cap. If the task requires N screenshots (e.g. bilingual UI) require N distinct checksums.
- **`command_result`:** `{command, exit_code, stdout_tail?}` — `exit_code` must be 0 and `command` must match the requirement if one is declared.
- **`log_output`:** non-empty, size-capped, and not a repeated/trivial string; must contain a declared marker/pattern if the requirement defines one.
- **`assertion`:** free-text assertions are **never sufficient alone** for tasks whose requirements demand a machine-verifiable kind.

Anti-fake checks (cross-cutting):

- **Claim-vs-evidence:** scan the agent's submission summary/message for claims ("tests pass", "all green", "UI complete", "screenshot attached", "builds successfully") and require the backing evidence kind to be present **and passing**. Keep the claim lexicon in a data table with tests; document it in `decisions.md`.
- **Replay detection:** same checksum already used by a *different task* (or an earlier, already-rejected attempt of this task) → `evidence.replayed`.
- **Freshness:** evidence `created_at` must be after the current lease start/attempt start; evidence referencing a `fencing_token` other than the current one is rejected (existing stale-lease logic must cover the new paths).
- **Secret scan on evidence payloads:** reuse the hook secret patterns (2.2); redact before display, flag `evidence.secret_detected`.
- Size limits and per-task evidence count caps (settings, sane defaults).

### 2.2 Hook engine

Lifecycle boundaries (from the doc): `before_claim`, `before_complete` (runs as part of evidence validation, before the task may leave `in_progress`), `before_review` (after validation, before entering `in_review`), `after_complete` (after merge; non-blocking kinds only). Scopes: `global` (workspace), `project`, `stage`, `phase`, `task`; the effective set for a task is the union, most specific first. Actions: `block`, `warn`, `notify`, `require_evidence`.

Sources: `plan` (declared in the plan JSON — extend `plan/model.rs` with an optional `hooks` array; immutable once the plan locks, like the rest of the plan) and `human` (created in the UI; versioned rows, audited, can be disabled but never silently deleted — keep history).

Built-in rule types (a closed enum with a JSON `params` schema validated at creation; unknown type = reject):

| Rule | Params | Evaluates on |
| :-- | :-- | :-- |
| `secret_scan` | built-in pattern set (AWS, GitHub, Stripe, private keys, JWT, generic high-entropy assignment) + optional extra regex | **added lines** of the real task diff + evidence payloads |
| `path_guard` | `deny_globs`, `allow_globs` | changed file paths |
| `forbidden_pattern` | regex, optional path globs | added lines |
| `max_diff_size` | files, lines | diff stats |
| `required_file_changed` | globs (e.g. migration needs test) | changed paths |
| `require_evidence_kind` | kind, count (e.g. 2 screenshots, per-language) | evidence set |
| `import_boundary` | `from_glob`, `deny_import_regex` | added lines in matching files (the simple form Phase 6 blueprint hooks will emit) |

Rules:

- Use a Rust `glob`/`globset` and `regex` crate with **bounded regex size/complexity** (no catastrophic backtracking — use the `regex` crate, not `fancy-regex`); evaluation has a wall-clock budget; timeout = `block` with `hook.timeout`.
- Persist `hooks` (id, scope, scope_ref, boundary, rule_type, params_json, action, severity, source, enabled, version, created_by, created_at) and append-only `hook_runs` (id, hook_id, hook_version, task_id, attempt_id, boundary, outcome `pass|warn|block|error`, findings_json, created_at). A `block` hook failing at `before_complete`/`before_review` drives `validation_failed` (task back to `in_progress` with the violations as feedback); at `before_claim` it rejects the claim with `hook.blocked`.
- `warn`/`notify` never block: they emit events (`hook.fired`) and are visible in the UI.
- **Waivers:** `hook_waive(hook_id, task_id|scope, reason)` is a human-only command → `policy_exceptions` row + audit. A waived hook records outcome `waived` in `hook_runs`. Leaders/agents cannot waive.
- MCP: `check_hooks(task_id)` (dry run for the agent — same engine, no state change) and `report_hook_violation(task_id, hook_id?, details)` (agent self-reports; recorded, audited, may open an escalation if severity=critical).
- The engine plugs into the merge gate as a `MergeCheck` implementation (`HookMergeCheck`) re-running `block` hooks on the final diff.

### 2.3 Reviewer routing & configurable review policy

Review policy (settings-backed, scoped workspace → project → stage → phase → task, most specific wins):

```
{ min_tier: "leader" (default) | "reviewer" | "specialist",
  allowed_agent_ids?: [...],         // allowlist
  pinned_agent_id?: ...,             // only this agent may review
  required_capabilities?: [...],     // e.g. security_audit
  require_human_approval: bool,      // human must approve in addition
  approvals_required: 1 (default)    // N distinct independent approvals
}
```

- On `validation_passed` the Hub resolves the **effective policy**, snapshots it into a `review_assignments`/`review_requests` row (task, attempt, policy_snapshot_json, status `open|claimed|done|reassigned`, claimed_by, review lease + fencing token, created_at).
- **Eligibility** (enforced in `get_review_queue` filtering *and* again in `post_review`): tier ≥ policy `min_tier`; in allowlist/pinned; has required capabilities; **not an agent that worked any attempt on the task**; not a revoked/paused agent; not already counted for this task's approvals.
- `get_review_queue` (MCP) returns only tasks the calling agent is eligible for. Add `claim_review(task_id)` / `release_review(task_id)` with a **review lease** (timeout setting, default 30 min, fenced, expiry returns it to the queue — extend the sweeper). Two reviewers must never review the same attempt concurrently.
- `post_review` keeps the existing checksum-match rule (inspected evidence ids+checksums == latest) and additionally records the policy snapshot, evidence set, hook-run ids inspected. With `approvals_required > 1` the task stays `in_review` until enough distinct eligible approvals; **any** rejection rejects.
- **Human controls (Tauri commands, audited):** `review_policy_get/set(scope, scope_ref, policy)`, `review_policy_effective(task_id)`, `review_reassign(task_id, to_agent_id|null)`, `review_pin(task_id, agent_id)`, `review_human_decide(task_id, approved, feedback, inspected)` (Human Sovereign approve/reject — recorded as a human review with actor `human`; the independence rule still applies to *agents*, a human may decide on anything). Changing the policy while a review is open re-snapshots only if the task has not been claimed by a reviewer yet.
- Anything that would leave a task with **zero eligible reviewers** (e.g. only the author is a leader) must surface as an `escalation` (`reason='no_eligible_reviewer'`, level `human`) and an event, not silently stall.

### 2.4 Escalation ladder

Extend `escalation.rs`; keep the Phase 2 human actions working.

- Triggers: rejection count ≥ threshold (default 3, existing), validation-failure loop ≥ `validation_failure_threshold` (default 5), critical `report_hook_violation`, `no_eligible_reviewer`, review lease abandoned repeatedly.
- **Level 1 `leader`:** an eligible Leader agent (≠ the task's worker; if the leader reviewed earlier it may still resolve) sees it in `get_escalations` and acts with `resolve_escalation(id, action, guidance)`: `send_back_with_guidance` (counter reset, guidance stored and shown in `get_task_context`), `reassign` (task → `pending`, failing agent excluded from the next claim), `request_human`. Leaders **cannot** approve the task, waive hooks, or edit the plan.
- **Level 2 `human`:** reached when the leader requests it, the leader's resolution is followed by another full threshold of failures, or the leader level times out (setting, default 60 min). Human actions = existing `escalation_resolve` set. Emit `escalation.opened` / `escalation.level_changed` / `escalation.resolved`.
- All transitions audited; the task stays `blocked(escalated)` until resolved. Add tests for the full ladder including timeout and "no leader exists → straight to human".

### 2.5 Evidence vault

`evidence/vault.rs`: content-addressed (SHA-256 of plaintext → path), AES-256-GCM with the `vault-key` keychain secret (generate on first use like `db-master-key`; same security rules: no plaintext fallback), atomic writes (tmp + rename), size caps, integrity check on read (checksum recomputed), `vault_verify` command that scans for missing/corrupt blobs and reports. Never place artifacts inside the target repo. Export (`evidence_export`) decrypts to a user-chosen path via a Tauri command (path validated, audited).

## 3. Track A work packages (in order)

| WP | Deliverable | Acceptance (tests required) |
| :-- | :-- | :-- |
| **P3-1** | Migration `0010`: `validation_runs`, `hooks`, `hook_runs`, `policy_exceptions`, `review_requests`, `review_leases` (or equivalent), `evidence_artifacts`, escalation columns (`reason`, `level`, `leader_agent_id`, `deadline_at`); append-only/immutability triggers for runs/exceptions; plan JSON `hooks` field | trigger tests; migration checksum test; fixture plan v2 with hooks |
| **P3-2** | Evidence vault + `post_evidence` artifact upload path (MCP + command), size/type limits | roundtrip, tamper detection, wrong key, large file, atomicity under crash |
| **P3-3** | Per-kind validators + parsers (test-output parsers with real captured fixtures per runner) | table-driven tests: pass/fail/zero-tests/garbage/mismatching claims per runner |
| **P3-4** | Anti-fake checks: claim lexicon, Hub-recomputed diff cross-check, replay, freshness, secret scan | `tests_pass_claim_without_test_output_is_rejected`, `fabricated_diff_rejected`, `replayed_evidence_rejected`, `zombie_agent_cannot_post_evidence` |
| **P3-5** | Hook engine (all rule types, scopes, boundaries, actions, waivers, plan-sourced + human-sourced), `before_claim`/`before_complete`/`before_review`/`after_complete` wiring, `HookMergeCheck`, MCP `check_hooks` / `report_hook_violation` | per-rule positive/negative tests; blocked claim; blocked completion returns violations to worker; waiver audited; leader cannot waive; ReDoS-style regex rejected/bounded |
| **P3-6** | Review policy + eligibility + review leases + `claim_review`/`release_review`/filtered `get_review_queue`/enriched `post_review`; human policy/reassign/pin/decide commands | self-review blocked (any attempt), worker-tier reviewer rejected under default policy, human changes policy → queue changes, pinned reviewer only, two reviewers can't hold the lease, expired review lease returns to queue, `approvals_required=2` flow, human decide audited |
| **P3-7** | Escalation ladder (leader → human) + `get_escalations`/`resolve_escalation` MCP tools + Tauri commands | full-ladder test, timeout, no-leader→human, leader can't approve/waive, guidance appears in `get_task_context` |
| **P3-8** | `MergeCheck` extras: hooks (from P3-5) and **optional** project `verify_command` (human-configured argv list, no shell, timeout, scrubbed env, runs in the task worktree **before** merge; failing = `merge_check_failed`, task back to `in_progress`). Skip this item entirely if it can't be made safe; say so in the report | verify_command pass/fail/timeout/never-runs-from-agent-input |
| **P3-9** | Commands, events, bindings, `ui-contract.md`, `mcp-dev.md` updates; E2E integration test (rmcp client): worker posts fake evidence → rejected with findings → posts real evidence → hook blocks secret → fixes → leader reviews → approved → merged → dependent unlocks; plus a variant where the human changes the reviewer mid-flight | all green; audit coverage test extended; `bun run hub:bindings` regenerated and committed |

New events (add to `lib/hub/events.ts` `HUB_EVENT_KINDS`): `evidence.posted`, `evidence.validated`, `evidence.rejected`, `hook.fired`, `hook.blocked`, `hook.waived`, `review.requested`, `review.claimed`, `review.released`, `review.reassigned`, `review.policy_changed`, `escalation.level_changed`, `escalation.resolved`, `vault.integrity_failed`.

### Phase 3 Definition of Done (backend)
- [ ] All of P3-1…P3-9 landed with the tests above; `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bunx tsc --noEmit`, `bun run lint` all green.
- [ ] A task cannot reach `in_review` without passing validation, anti-fake, and `block` hooks; cannot be approved by anyone who worked it; reviewer set is configurable by the human and enforced.
- [ ] No blocking Hub work on tokio threads (use the existing `spawn_blocking` helper for every new async command / MCP tool).
- [ ] Perf: validation + hook evaluation for a 2,000-line diff < 500 ms on the encrypted file DB (add the test, record numbers in `decisions.md`).
- [ ] `.docs/ui-contract.md` documents every new command/event/error code; `.docs/decisions.md` has D11–D18 and any new decisions.

---

# TRACK B — UI WIRING

Goal: the existing screens show **real Hub data** and drive **real Hub commands**. No visual redesign. Today `components/dashboard/DashboardPage.tsx` has an empty `<main>`, `LeftSidebar` has hard-coded nav counts/sessions/projects, `RightSidebar` and `SettingsModal` are static. Start Track B in parallel once P3-1 is committed; U1–U4 only need the Phase 2 surface and should not wait for Track A.

### U1. Data layer (`lib/hub/react/`)
- `HubProvider` (client component in `app/layout.tsx` or `AppShell`): detects Tauri (`"__TAURI_INTERNALS__" in window`). Outside Tauri (plain `bun dev` in a browser) render an `EmptyState` ("Open in the Hierarchy desktop app") instead of throwing — never import-time crash.
- `useHubQuery(key, fetcher, {invalidateOn: kinds[]})` / `useHubMutation`: caching in a tiny store (no heavy dependency unless justified; if you add TanStack Query verify the current v5 API). Subscribes once to `hub://event`; invalidates by `kind`/`entity`; **on a `seq` gap or reconnect, refetch everything visible** (the DB is authoritative, events are hints).
- Active context (`useActiveWorkspace`, `useActiveProject`): persisted via existing `settings` commands (not localStorage); first-run flow when no workspace exists (create/open workspace via the selector commands).
- Error handling: `HubError` → typed `Alert`/toast mapping on `code` (never on `message`); `retryable` errors offer retry; `db.wrong_key` / `keychain.*` / `db.corrupt` show a blocking, non-dismissable error screen with the documented recovery text.
- Loading/empty/error states for every wired view using existing `EmptyState`, `Alert`, skeleton via existing classes (add a minimal skeleton only if none exists).

### U2. Shell (`AppShell`, `Titlebar`, `LeftSidebar`)
- Real workspace switcher + project list (`workspace_*`, `project_*`); project menu actions map to real commands (`copy name` = clipboard; `settings` opens project settings; `pin` = setting; `show in explorer` = Tauri opener with a **minimal capability scope** limited to the project root; `delete` = only if a command exists, else render disabled with tooltip).
- Nav counts from the Hub (pending tasks, review queue size, audit count). Items with no backend yet (Architecture, Memory, Group Chat sessions) stay visible per the design but **must not show invented numbers**: hide the count or show nothing, and remove the hard-coded `SESSIONS`/sample data from shipped code paths.
- Paused/budget-paused/MCP status indicator in the titlebar (`mcp.status`, `budget.paused`, project paused) with the human **pause/resume** action.

### U3. Overview / Project Dashboard (`DashboardPage` `<main>`)
Compose from existing components (`KpiCard`, `Progress`, `AgentCard`, `TaskRow`, `StatusBadge`, `Tabs`, `Tag`, `EmptyState`): stage timeline & progress, KPI row (tasks by state, cost burn vs budget, open escalations, review queue), live agent cards (agents + leases), blockers list (blocked/escalated, paused, merge-failed). Plan import/lock flow entry points (`plan_import`, `plan_lock`, stage sign-off) with the validation errors rendered. Follow the layout in `.design/Hierachy.svg` if it specifies one; otherwise keep it simple and list it under "Needs design".

### U4. Task detail (RightSidebar or split inspector)
Selecting a `TaskRow` shows: state + transition history, lease/agent, worktree/branch/merge status, dependencies, rejection feedback + guidance, evidence list, validation findings, hook runs, reviews, escalation. Selected task lives in client state/URL **query param** (static export — no dynamic route segments).

### U5. Phase 3 screens (after the matching backend packages land)
- **Review queue** page/panel: queue with eligibility info, assignment, claim state, **reviewer policy editor** (scope picker workspace/project/stage/phase/task; min tier, allowlist, pinned agent, required capabilities, require-human-approval, approvals required), **reassign/pin** actions, and **human approve/reject** with the inspected-evidence list sent back verbatim (ids+checksums).
- **Evidence Vault** view: list by task/kind, text/log viewer, diff viewer (Shiki per the doc — verify the current package/API; lazy-load it), screenshot viewer, checksum + integrity badge, export (`evidence_export`).
- **Hooks** view: list/create/edit/disable human hooks (form generated from each rule type's schema), plan-sourced hooks read-only, trigger history from `hook_runs`, **waive** flow with mandatory reason.
- **Escalation inbox**: open escalations with level, history, guidance form (human actions).
- **Audit Log** page (the nav item already exists): filters (`AuditFilterDto`), pagination, **verify chain** button showing `VerifyReportDto`.
- **Agents & tokens** (settings): list agents, issue token (plaintext shown **once** with copy, never stored client-side), revoke; MCP status + endpoint/connection snippet from `mcp.status`.
- **Settings modal:** wire only the rows that have a Hub setting behind them (budgets, rejection/validation thresholds, lease/review-lease timeouts, review policy default, evidence limits). Remove or disable rows with no backend; don't fake persistence.

### U6. Quality bar for Track B
- No `any`, no hand-edited `lib/hub/bindings/*` (regenerate with `bun run hub:bindings`).
- `bunx tsc --noEmit`, `bun run lint`, `bun run build` (static export) all green; add a minimal test setup (vitest + Testing Library; verify current versions) covering the data layer (event invalidation, seq-gap refetch, error mapping, non-Tauri fallback) and at least the review-policy form.
- Manual verification script in `.docs/ui-contract.md` ("Smoke test"): run `bun tauri dev`, create workspace → project → import fixture plan → lock → connect an MCP client → watch the task move through states live in the UI → human changes reviewer → review → merge. Report which steps you actually executed.
- Accessibility basics: keyboard reachable actions, labels on icon buttons (existing `IconButton` conventions), focus management in dialogs.

## 4. Explicit non-goals (do NOT build)
- LLM-based validation or review, embeddings, or any network calls.
- User-authored hook **scripts**, a plugin system, or hook marketplace.
- The tier-aware task router, capability probing/trust transitions, stdio/SSE transports (Phase 4).
- AST/graph indexer, WebGL canvas, blueprint-derived hooks generation, spec ingestion pipeline, change orders (Phases 5–6).
- Shared memory, group chat backend, memory extraction (Phase 7). `after_complete` hooks must **not** depend on memory.
- RBAC/OIDC/app-lock/installers (Phase 8).
- Any UI visual redesign.

## 5. Reporting back
When done, post: commit list; per-WP status; test counts and the exact commands you ran with results; anything stubbed or skipped and **why**; the perf numbers; the list of screens under "Needs design"; any decision you made that isn't in `decisions.md` yet (add it). If blocked on a security/data-integrity issue, stop and report instead of working around it.
