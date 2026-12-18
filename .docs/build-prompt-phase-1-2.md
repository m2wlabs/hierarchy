# Build Prompt — Hierarchy Phases 1 & 2 (Backend-first)

> Hand this whole file to the implementing AI. It is self-contained. Source of truth for product vision: `.docs/hierarchy.md`. Where this prompt and `hierarchy.md` disagree, **this prompt wins** (the decisions in §2 were made by the product owner after `hierarchy.md` was written).

---

## 0. Your role & ground rules

You are a senior Rust/Tauri engineer building the **backend core ("the Hub") of Hierarchy**, a local-first desktop app that governs AI coding agents under a strict chain of command (spec → Hub → leaders → reviewers → workers) with an enforced state machine, evidence gates, peer review, and an audit log.

Scope of this job: **Phase 1 (Desktop & Data Foundation)** and **Phase 2 (Core State Machine & Worktrees)**, plus a **minimal MCP stub** so Phase 2 can be exercised by a real agent client. Nothing from Phase 3+ unless listed here as a deliberate stub.

Rules:

1. **Backend first.** ~90% of the work is Rust. The UI is still being designed in Aurer by the product owner. **Do not redesign, restyle, or rewire existing screens.** Instead, expose a clean, typed command/event surface and document it in `.docs/ui-contract.md` (§8) so the owner knows exactly what to change in the UI later.
2. **Work in vertical, committed slices** following the work packages in §6/§7. After each work package: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` must pass before moving on.
3. **Commit messages must be factual and must NOT contain AI attribution** (`Co-Authored-By`, `Generated with`, etc.). The repo's `.githooks/commit-msg` rejects them (enable with `git config core.hooksPath .githooks`). Use conventional-style messages, e.g. `feat(hub): add hash-chained audit log`.
4. **Verify dependency versions and APIs against current docs** (docs.rs / crates.io) before coding. Crate names below are *suggestions*, not guarantees. Do not rely on memory of APIs.
5. **Next.js caveat (from `AGENTS.md`):** this repo uses a Next.js version with breaking changes. Before writing *any* frontend code, read the relevant guides in `node_modules/next/dist/docs/`. Frontend is `output: "export"` (static) running inside Tauri — all `invoke` calls are client-side only (`"use client"`).
6. If something in this prompt is impossible or a decision is missing, **stop and report** rather than silently improvising on anything security- or data-integrity-related. For minor choices, decide, and record the decision in `.docs/decisions.md` (one short entry each).
7. No placeholders/`todo!()`/`unimplemented!()` in shipped code paths. Every public Hub operation has tests.

---

## 1. Current repo state (do not re-scaffold)

- Frontend: Next.js (static export) + React 19 + Tailwind 4, package manager **bun**. `app/`, `components/{shell,ui,dashboard,group-chat,settings,brand}`. Currently **static mock UI** — no real data, no `invoke` calls.
- Tauri 2 shell: `src-tauri/` with a bare `lib.rs` (only `tauri_plugin_log` in debug), `Cargo.toml` (edition 2024, rust-version 1.92), `tauri.conf.json` (800×600 window, **`csp: null`**), capability `default.json` (`core:default`).
- Toolchain present: git 2.53, cargo 1.100.
- Docs: `.docs/hierarchy.md` (vision), `.docs/settings.md` (settings modal spec — use it as a hint for which knobs must be configurable: lease duration, renewal limit, rejection threshold, budget caps, worktree folder, branch prefix, base branch, etc.).
- Design artifacts: `.design/` (Aurer). Ignore for this job.

---

## 2. Binding decisions (already made — do not relitigate)

| # | Decision |
| :-- | :-- |
| D1 | **The Hub is written in Rust, inside the Tauri process.** The Node.js/TypeScript/Drizzle Hub in `hierarchy.md` §10 is **dropped**. SQLite via `rusqlite` (sync) wrapped behind an async-friendly single-writer/DB-actor or pooled design. |
| D2 | **Cargo workspace layout:** a pure-Rust library crate `hierarchy-hub` (no `tauri` dependency; all domain logic, DB, git, MCP) + the existing `src-tauri` crate as a thin shell (commands, events, window/lifecycle, dialogs). This keeps the Hub testable headless and reusable later (e.g. a CLI or MCP stdio bridge). |
| D3 | **Git operations shell out to the system `git` CLI** (not libgit2). Verify `git` exists and is ≥ 2.30 at startup; surface a typed error if not. |
| D4 | **One global app database** in the Tauri `app_data_dir` (not per-workspace). Workspaces are rows. Rationale: memory promotion Project → Workspace → Global (Phase 7) needs cross-workspace queries. |
| D5 | **Security scope:** REAL in these phases = OS-keychain secret store, **encrypted SQLite (SQLCipher) with the key held in the keychain**, append-only **hash-chained audit log**, restrictive CSP + least-privilege Tauri capabilities, workspace selector. **DEFERRED to Phase 8** = RBAC enforcement, OIDC/SAML, app-lock UI. (Design the actor model so RBAC can be added without schema breaks — see §5.2.) |
| D6 | **A minimal MCP server is built in Phase 2** (not Phase 4) using the official Rust MCP SDK (`rmcp`), **loopback HTTP (Streamable HTTP) transport only**, so the state machine can be driven by a real agent client and an integration test. stdio bridge / SSE / capability probing / tier-aware routing remain Phase 4. |
| D7 | **Externalized truth:** plans, evidence, audit, memory live in Hierarchy's DB — never inside the target repository. Per-task worktrees live **outside** the target repo working tree, by default at `<app_data_dir>/worktrees/<project_id>/task-<task_id>/`. |
| D8 | **Integration branch model:** Hierarchy creates `hierarchy/integration/<project_slug>` from the configured base branch and merges approved task branches into it from a **dedicated integration worktree**. Hierarchy **never touches the user's checked-out branch or working directory**. Merging the integration branch into the base branch is a human action (out of scope). |
| D9 | Money is **integer micro-USD** (`i64`), never floats. Time is **UTC unix milliseconds** (`i64`). IDs are **UUIDv7** strings (sortable). |
| D10 | Every state mutation and its audit record are written **in the same SQLite transaction**. Events are published to the UI/agents **only after commit**. |

---

## 3. Target architecture

```text
src-tauri/
  Cargo.toml                 # [workspace] members = [".", "hub"]
  hub/                       # crate: hierarchy-hub  (NO tauri dependency)
    Cargo.toml
    migrations/              # 0001_*.sql, 0002_*.sql ...  (embedded, run at startup)
    src/
      lib.rs                 # Hub struct: owns Db, Clock, SecretStore, EventBus, services
      error.rs               # HubError (thiserror) + stable error codes for the UI
      clock.rs               # trait Clock { now_ms() }  + SystemClock + FakeClock
      ids.rs                 # uuid v7 helpers, typed ID newtypes
      events.rs              # EventBus (tokio broadcast) + HubEvent enum
      security/{mod,secret_store,keychain,crypto}.rs
      db/{mod,pool_or_actor,migrate,tx}.rs
      audit/{mod,chain}.rs
      workspace/{mod,repo}.rs
      graph/{mod,schema_only}.rs          # Phase 1: tables + repo fns only
      plan/{mod,model,import,validate}.rs # Phase 2
      state/{mod,machine,transitions,guards}.rs
      lease/{mod,sweeper}.rs
      locks.rs                            # resource/path locks
      git/{mod,cli,worktree,merge}.rs
      cost/{mod,prices,guard}.rs
      evidence/mod.rs                     # Phase 2: minimal append-only store + structural validator trait
      review/mod.rs
      agents/mod.rs                       # minimal registry (declared caps only)
      mcp/{mod,tools,auth}.rs             # rmcp loopback HTTP server
  src/
    lib.rs                   # builds Hub in setup(), manages state, registers commands, forwards events
    commands/{workspace,audit,plan,task,git,cost,agents,system}.rs
lib/hub/                     # (frontend) thin typed wrapper over invoke() + event subscribe; generated DTO types
.docs/ui-contract.md         # generated/maintained deliverable (§8)
.docs/decisions.md           # running decision log
```

Suggested crates (verify current versions): `rusqlite` (feature `bundled-sqlcipher-vendored-openssl` or the platform-appropriate SQLCipher feature), `rusqlite_migration` (or `refinery`), `keyring` (v3+), `sha2`, `hex`, `rand`, `uuid` (v7), `serde`/`serde_json`, `thiserror`, `tracing`, `tokio`, `ts-rs` (DTO → TypeScript), `rmcp` (+ its streamable-http server feature, `axum`), `proptest`, `tempfile`, `globset`/`path-clean`, `slug`, `regex`.

**SQLCipher risk (Windows):** vendored OpenSSL typically needs Perl + MSVC. Try it first. If it cannot build on this machine, **stop and report** with the exact error and proposed fallback (e.g. `bundled-sqlcipher` with prebuilt OpenSSL via vcpkg). Do **not** silently ship an unencrypted DB.

**Concurrency model:** SQLite in WAL mode, `foreign_keys=ON`, `busy_timeout` set, `synchronous=NORMAL`. All writes use `BEGIN IMMEDIATE`. Prefer a single dedicated writer thread (actor) plus read connections, or a small pool; whichever you pick, document it in `decisions.md`. Public Hub API is `async`.

---

# PHASE 1 — Desktop & Data Foundation

**Goal:** a signed-ready Tauri shell that boots a Hub with an encrypted, migrated SQLite database whose key lives in the OS keychain; a working workspace selector; and a tamper-evident audit log that every later phase writes through.

### 4. Phase 1 work packages

#### P1-1. Workspace & crate scaffolding
- Convert `src-tauri` into a Cargo workspace; add crate `hub` (`hierarchy-hub`). Move nothing UI-related.
- Add `HubError` with stable machine-readable `code` strings (e.g. `workspace.not_found`, `db.locked`, `keychain.unavailable`) + human `message`; implement `serde::Serialize` so Tauri commands return it to JS intact.
- Add `Clock` trait (+ `FakeClock`) and typed IDs. **Nothing in the Hub may call `SystemTime::now()` directly** except `SystemClock`.
- `tracing` logging to a rolling file under `<app_data_dir>/logs/` + console in debug. **Logging must never include secrets** (test it: log a keychain-fetched key path and assert redaction wrapper `Secret<T>` prints `***`).
- Add scripts to `package.json`: `hub:test`, `hub:lint`, `hub:fmt` (wrapping the cargo commands with `--manifest-path src-tauri/Cargo.toml --workspace`).
- **Acceptance:** `cargo test --workspace` green; `bun run tauri dev` still launches the existing UI unchanged.

#### P1-2. OS keychain secret store
- `trait SecretStore { get, set, delete }` returning `Secret<Vec<u8>>`/`Secret<String>`. Implementations: `KeychainStore` (via `keyring`, service = `com.hierarchy.app`) and `MemoryStore` (tests only, `#[cfg(test)]` or behind a feature).
- Well-known entries: `db-master-key` (32 random bytes from the OS CSPRNG, base64/hex encoded, generated on first run), reserved names for `vault-key` (Phase 3/8) and `agent-token-signing` (used in Phase 2 MCP).
- **Fail closed:** if the keychain is unavailable/locked/denied, the Hub must refuse to open the DB and return `keychain.unavailable` with an actionable message. **No plaintext-file fallback. Ever.**
- Handle Windows Credential Manager size limits and "entry exists but value corrupt" (return a distinct error; never auto-regenerate a key over an existing DB — that would orphan the data; require explicit human recovery flow = just a clear error for now).
- **Acceptance:** tests with `MemoryStore`; a manual-verification note for real keychain on Windows (documented in `decisions.md`); integration test (ignored by default, `--ignored`) hitting the real keychain with a throwaway entry name.

#### P1-3. Encrypted SQLite + migrations
- Open `<app_data_dir>/hierarchy.db` with SQLCipher; key from `SecretStore`. Pragmas as in §3. On wrong key / corrupt DB: typed error, no panic.
- Migration runner embedded in the binary; migrations are forward-only, numbered, each idempotent-safe inside a transaction; record applied versions + checksums; refuse to start if a previously applied migration file was modified (checksum mismatch).
- Provide `Db::integrity_check()` (`PRAGMA integrity_check` + `foreign_key_check`).
- **Acceptance:** tests: fresh DB migrates; re-run is a no-op; tampered migration checksum is rejected; opening with the wrong key fails cleanly; file on disk is not readable as plain SQLite (assert the first 16 bytes ≠ `SQLite format 3\0`).

#### P1-4. Phase 1 schema (migration `0001`)
Create these tables with sensible indexes, `NOT NULL`/`CHECK` constraints, and FKs (`ON DELETE RESTRICT` by default — nothing governed is ever hard-deleted):

- `app_meta(key PK, value)` — schema/app version, install id.
- `workspaces(id PK, name UNIQUE, description, root_path NULL, status CHECK IN ('active','archived'), created_at, updated_at, last_opened_at NULL)`.
- `settings(scope CHECK IN ('computer','workspace','project'), scope_id NULL, key, value_json, updated_at, PRIMARY KEY(scope, scope_id, key))` — three-bucket model from `settings.md` (secrets are **never** stored here; they go to the keychain).
- `projects(id PK, workspace_id FK, name, slug, repo_path NULL, base_branch NULL, status CHECK IN ('draft','active','paused','completed','archived'), current_plan_version_id NULL, created_at, updated_at, UNIQUE(workspace_id, slug))` — minimal now, extended in Phase 2 via later migration (no editing `0001` after merge).
- `audit_log` — see P1-5.
- `graph_nodes(id PK, project_id FK, graph_kind CHECK IN ('blueprint','live'), node_type, label, parent_id NULL FK self, path NULL, plan_task_id NULL, x REAL, y REAL, w REAL, h REAL, status NULL, metadata_json, created_at, updated_at)` and `graph_edges(id PK, project_id FK, graph_kind, source_id FK, target_id FK, edge_type, metadata_json, created_at)`. **Schema + repository functions (insert/get/list/update layout/delete) + tests only.** The renderer/indexer are Phases 5–6. Index by `(project_id, graph_kind)`, `parent_id`, and `path`.

#### P1-5. Hash-chained, append-only audit log
- Table: `audit_log(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE, ts, actor_type CHECK IN ('human','agent','system','policy'), actor_id TEXT NULL, action TEXT, entity_type TEXT, entity_id TEXT NULL, workspace_id NULL, project_id NULL, payload_json TEXT, prev_hash TEXT, hash TEXT)`.
- **Hash:** `hash = SHA-256( prev_hash || 0x00 || canonical_record )`, where `canonical_record` is a *specified, deterministic* serialization (fixed field order, length-prefixed or canonical JSON — write the exact spec in `decisions.md` and unit-test it with fixed vectors). Genesis `prev_hash` = 64 zeros.
- **Append-only enforced in the database:** `BEFORE UPDATE` and `BEFORE DELETE` triggers that `RAISE(ABORT, ...)`; also no Hub API that updates/deletes. Test that raw SQL `UPDATE`/`DELETE` fails.
- API: `audit::append(tx, AuditEntry) -> AuditRecord` (**must take the caller's open transaction** — D10), `audit::list(filter, page)`, `audit::verify_chain(range) -> VerifyReport { ok, checked, first_bad_seq }`.
- Append must be safe under concurrency (the `prev_hash` read and insert occur inside the same `BEGIN IMMEDIATE` tx).
- Redact secrets in `payload_json` with a conservative redactor (keys named `*token*`, `*secret*`, `*password*`, `*api_key*`; common key patterns like `sk-…`). Unit-test it.
- Every Phase 1 mutation (workspace create/rename/archive/open, setting change, app first-run, key generation event — *event only, never the key*) writes an audit row.
- **Acceptance:** property/unit tests: chain verifies after N random appends across threads; flipping one byte in any stored row (via a test-only raw connection that bypasses triggers) makes `verify_chain` report the exact bad `seq`.

#### P1-6. Workspace service + selector commands
- Service: `create_workspace(name, description?, root_path?)`, `list_workspaces(include_archived)`, `get_workspace`, `rename_workspace`, `archive_workspace` / `unarchive`, `open_workspace` (sets `last_opened_at`, remembers as "current" in `settings(scope='computer', key='current_workspace_id')`), `recent_workspaces(limit)`. Validate names (trim, 1–80 chars, unique case-insensitively), validate `root_path` exists and is a directory when provided (canonicalize; reject paths inside Hierarchy's own data dir).
- Folder picking: implement a Tauri command that opens the native folder dialog **from Rust** (`tauri-plugin-dialog`, `blocking_pick_folder` or async equivalent) so the frontend gets no filesystem permission.
- Tauri commands (thin wrappers; all return `Result<T, HubError>`; DTOs derive `ts_rs::TS`): `workspace_create`, `workspace_list`, `workspace_get`, `workspace_rename`, `workspace_archive`, `workspace_open`, `workspace_recent`, `workspace_pick_folder`, `settings_get`, `settings_set`.
- Emit `hub://event` Tauri events for workspace changes (see §8 event envelope).
- **Acceptance:** service unit tests; command-layer smoke tests (call the same service fns); an audit row exists for every mutation.

#### P1-7. Shell hardening & boot sequence
- Boot order in `setup()`: init logging → resolve `app_data_dir` → keychain → open/migrate DB → verify audit chain tail (last 1,000 rows; full verify on demand) → construct `Hub` → `app.manage(hub)` → start event forwarder → show window. Any failure renders a clear fatal-error state (return an error from setup and show a native dialog) — never a blank window.
- Replace `csp: null` with a restrictive CSP that still permits the Next dev server in dev (`http://localhost:3000`, ws for HMR) and only `self` + `ipc:` + `http://ipc.localhost` in prod. Document each directive.
- Capabilities: keep `core:default` + only the specific `dialog` permission needed. **Do not enable** `fs`, `shell`, `sql`, or `http` plugins for the frontend. The frontend talks to the Hub only through custom commands.
- Single-instance (`tauri-plugin-single-instance`) so two Hub processes never open the same DB.
- Window: leave the default size alone unless required; do not touch visual design.
- **Acceptance:** app boots with fresh and existing data dir; killing the app mid-write leaves a verifiable DB; second launch focuses the first window.

#### P1-8. Frontend plumbing (minimal, no redesign)
- Create `lib/hub/` with: generated types (from ts-rs, checked in, regenerated by a script), `client.ts` (typed `invoke` wrappers returning `Result`-style values or throwing typed `HubError`), and `events.ts` (`subscribe(kind, handler)` over the single `hub://event` channel).
- Add a **dev-only** route (e.g. `app/dev/hub/page.tsx`, enabled only when `NEXT_PUBLIC_HUB_DEV=1` and excluded otherwise) with the barest possible controls: workspace list/create/open/archive, audit log table with "Verify chain" button, DB integrity check button. Unstyled/utility-class only. Its purpose is manual verification for the owner, nothing more.
- **Do not edit** `components/shell`, `components/dashboard`, `components/group-chat`, `components/settings`, or `components/ui`.
- **Acceptance:** `bun run build` (static export) succeeds with the dev route disabled; with it enabled the owner can create a workspace and see the audit row appear live.

### Phase 1 Definition of Done
- [ ] Fresh install creates keychain entry, encrypted DB, runs `0001`; restart reopens it.
- [ ] Wrong/missing keychain key → clear error, DB untouched.
- [ ] Audit chain verifies; tampering detected at exact row; DB triggers block UPDATE/DELETE.
- [ ] Workspace CRUD + selector works through Tauri commands; every mutation audited in-transaction.
- [ ] CSP restrictive; no fs/shell/sql plugin exposed; single-instance enforced.
- [ ] `.docs/ui-contract.md` Phase 1 section written; `.docs/decisions.md` populated.
- [ ] fmt/clippy/test green; `bun run build` green.

---

# PHASE 2 — Core State Machine & Worktrees

**Goal:** a governed execution engine. A locked plan (Stages → Phases → Atomic Tasks) can be imported; tasks are claimed under timed leases with fencing tokens, flow through a strict state machine to `approved`, are isolated in per-task Git worktrees, merge through a gate, are serialized when they touch overlapping resources, and are protected by cost circuit breakers — all drivable by a real MCP client.

### 5. Phase 2 design (read fully before coding)

#### 5.1 Plan model & immutability
- Tables (migration `0002+`): `plan_versions(id, project_id, version INT, spec_hash, blueprint_hash NULL, status CHECK IN ('draft','locked','superseded'), locked_at NULL, locked_by NULL, created_at)`, `stages(id, plan_version_id, ordinal, name, description, entry_criteria_json, exit_criteria_json, status CHECK IN ('locked','active','complete'))`, `phases(id, stage_id, ordinal, name, description, status CHECK IN ('pending','active','complete'))`, `tasks(...)` (see 5.3), `task_dependencies(task_id, depends_on_task_id)`.
- **Plan import (stand-in for the Phase 6 ingestion engine):** `plan_import(project_id, PlanDraft JSON)` where `PlanDraft` is a strict, versioned JSON schema (`schema_version: 1`) you define and document with a full example in `.docs/plan-schema.md` + a JSON fixture used by tests. Validate:
  - ≥1 stage; each stage has non-empty **entry and exit criteria**; each phase has ≥1 task; stage/phase/task ordinals are unique/contiguous.
  - **Every task has ≥1 machine-verifiable evidence requirement** (`required_evidence: [ {kind: test_output|file_diff|screenshot|command_result|log_output|assertion, ...} ]`). Reject otherwise.
  - Dependency graph is acyclic and references only tasks in the same plan.
  - `min_tier` ∈ {worker, specialist, reviewer, leader}; `required_capabilities` is a list of strings; `lock_keys` / `touches_paths` optional.
  - Counts in `hierarchy.md` §6 (5–15 stages, etc.) are **ingestion targets, not hard limits** here — warn, don't reject.
- `plan_lock(plan_version_id)` is a **human-only** action (see 5.2). After lock: definitional columns of stages/phases/tasks are immutable (enforce with DB triggers **and** Hub code; test that raw `UPDATE tasks SET title=...` on a locked plan aborts). Only state/lease/counters columns change. Agents can never reach any plan-mutating code path.
- Exactly one `locked` plan version per project is current (`projects.current_plan_version_id`). Re-versioning via Change Orders is Phase 6 — but leave the schema ready (`superseded`).
- `projects` migration additions: `repo_path`, `base_branch`, `integration_branch`, `paused_reason`.
- Project creation command: `project_create(workspace_id, name, repo_path, base_branch?)` — validate `repo_path` is a git repo (`git rev-parse --show-toplevel`), working tree may be dirty (we never touch it), detect default branch if `base_branch` omitted.

#### 5.2 Actors & authority (RBAC-ready, not RBAC-enforced)
Every Hub operation takes an `Actor { kind: Human | Agent | System, id, tier: Option<Tier>, roles: Vec<Role> }`. In these phases:
- **Human** (the app user, via Tauri commands) may do human-only things (lock plan, resume paused tasks, resolve escalations, adjust budgets, force-release a lease). All human overrides are audited with `actor_type='human'`.
- **Agent** (via MCP) identified by bearer token → `agent_id`; may only call the agent-facing operations, only on tasks they legitimately hold.
- **System** = Hub-internal (lease sweeper, cost guard, merge gate).
- `roles` is carried but only a default `owner` role is assigned to the local human. Phase 8 will enforce. Keep every permission check in a single `authorize(actor, action, resource)` function so Phase 8 is a drop-in.

#### 5.3 Tasks & the state machine
Task columns (beyond definitional ones): `state`, `version INT` (optimistic concurrency), `assigned_agent_id NULL`, `rejection_count INT DEFAULT 0`, `block_reason NULL`, `merge_status CHECK IN ('not_ready','pending','merged','conflict','failed') DEFAULT 'not_ready'`, `branch_name NULL`, `worktree_path NULL`, `base_commit NULL`, `head_commit NULL`, `merge_commit NULL`, `min_tier`, `required_capabilities_json`, `required_evidence_json`, `lock_keys_json`, `touches_paths_json`, `created_at`, `updated_at`.

**States:** `pending`, `claimed`, `in_progress`, `evidence_posted`, `in_review`, `approved`, `blocked`.
(`blocked` covers: escalated rejection loop, budget pause, project pause, manual hold. It always carries a typed `block_reason` and the `resume_to` state.) "Rejected" is an **event** (increments `rejection_count`), not a resting state.

**Transitions** (implement as a pure function `fn next(state, event, ctx) -> Result<State, IllegalTransition>` in `state/transitions.rs`, with a table-driven test over the **full state × event matrix** asserting every illegal pair is rejected, plus a `proptest` that random event sequences never reach an illegal state):

| From | Event | To | Who / guard |
| :-- | :-- | :-- | :-- |
| pending | `claim` | claimed | Agent; deps all `approved` **and merged**; tier/capability check; lock check; budget preflight; project active; lease granted |
| claimed | `start` | in_progress | lease holder (worktree is created here or at claim — pick one, document) |
| claimed / in_progress | `lease_expired` | pending | System; preserves diagnostics (5.5) |
| claimed / in_progress | `release` | pending | lease holder or Human |
| in_progress | `post_evidence` | evidence_posted | lease holder; evidence record(s) stored |
| evidence_posted | `validation_failed` | in_progress | System (structural validator, 5.6) |
| evidence_posted | `validation_passed` | in_review | System; lease released; routed to review queue |
| in_review | `reject` | in_progress | Reviewer ≠ author; `rejection_count += 1`; **if count ≥ threshold → `blocked`(escalated) instead** |
| in_review | `approve` | approved | Reviewer ≠ any agent who worked the task; referenced evidence ids + checksums must match latest evidence |
| approved | `merge_ok` | approved (merge_status=merged), unlocks dependents | System (5.4) |
| approved | `merge_conflict` | in_progress | System; reason `merge_conflict`; re-review required after fix |
| any non-approved | `budget_pause` / `project_pause` / `hold` | blocked | System / Human |
| blocked | `resume` | `resume_to` | Human only |

Rules that must hold:
- **No agent can skip a state or approve their own work.** Reviewer identity ≠ author of *any* attempt on that task (stricter than "≠ latest author").
- **Fencing tokens:** every claim creates a lease with a monotonically increasing `fencing_token`. Every agent mutation (`renew`, `release`, `post_evidence`, `request_review`) must present the current token; stale tokens (from an expired lease) are rejected with `lease.stale`. Test the race: agent A's lease expires, agent B claims, A (zombie) tries to post evidence → rejected.
- **Optimistic concurrency:** transitions take `expected_version`; mismatch → `state.conflict` (retryable).
- **One choke point:** *all* transitions go through `Hub::apply_event(task_id, event, actor, expected_version?)` which does, in one `BEGIN IMMEDIATE` tx: load → authorize → guard → compute next → update row (`version+1`) → insert `task_transitions` row (`from,to,event,actor,reason,ts`) → append audit row → commit → publish event. Nothing else may write `tasks.state`. Add a test (or a DB trigger) enforcing that `tasks.state` only changes alongside a `task_transitions` insert.
- **Stage/phase advancement** (computed by Hub after relevant transitions, never by agents): a phase is `complete` when all its tasks are `approved` + `merged`; a stage advances only when all its phases are complete, **zero** tasks are `blocked`, every completed task has ≥1 evidence record, and the stage's exit criteria are satisfied. Implement exit/entry criteria as a small typed enum evaluated by the Hub (`AllPhasesComplete`, `NoBlockedTasks`, `AllTasksHaveEvidence`, `ManualHumanSignoff { signed_by, at }`); free-text criteria are display-only and require `ManualHumanSignoff`. Next stage unlocks only when the previous is `complete` and its own entry criteria pass.

#### 5.4 Per-task Git worktrees & merge gate
Implement in `git/` using `std::process::Command`/`tokio::process` with **argument arrays only (never shell strings)**, `GIT_TERMINAL_PROMPT=0`, a hidden console window on Windows (`CREATE_NO_WINDOW`), captured stdout/stderr, timeouts, and structured errors containing the failing command + stderr (secrets scrubbed).
- Startup check: `git --version` ≥ 2.30.
- **Per-repo async mutex** serializing operations that touch a repo's `.git` (worktree add/remove, branch create, merge) to avoid `index.lock` races.
- `project_init_integration(project)`: create `hierarchy/integration/<slug>` from `base_branch` and a dedicated integration worktree under `<app_data_dir>/worktrees/<project_id>/_integration`. Idempotent.
- `worktree_create(task)`: branch `hierarchy/task-<task_id>` (prefix configurable via settings; default `hierarchy/`) from the **current integration branch head**; worktree at `<worktree_root>/<project_id>/task-<task_id>`; record `branch_name`, `worktree_path`, `base_commit`. Handle Windows long paths (`core.longpaths`), CRLF (`core.autocrlf` is left to user config but do not alter it), and a pre-existing stale worktree (`git worktree prune`, then repair or recreate; never delete anything outside the worktree root — **canonicalize and assert path containment before every removal**).
- **Merge gate** (after `approve`): in the integration worktree, require clean state, `git merge --no-ff --no-edit <task_branch>`. Success → record `merge_commit`, set `merge_status='merged'`, emit `task.merged` with `changed_files` (`git diff --name-status <before>..<after>`) — this is the hook Phase 5 will use to update the Live Codebase Map. **Conflict** → `git merge --abort`, `merge_status='conflict'`, transition `merge_conflict` (task returns to `in_progress`, requires re-review after rebase). Merge check is behind a `trait MergeCheck` so Phase 3 can add test-run/hook checks; Phase 2 ships only the conflict check.
- Cleanup after successful merge: remove the task worktree (`git worktree remove`), **keep** the branch ref. Setting for auto-cleanup default `true`.
- Expose read helpers for the UI: `git_task_diff(task_id)` (stat + unified diff, size-capped), `git_worktree_status(task_id)`.
- **Dependency locking / serialization:** `resource_locks(lock_key, task_id, acquired_at)` acquired at `claim` and released when the task reaches approved+merged, is released, or expires. Two tasks conflict if they share a `lock_key` (e.g. `db-migrations`) **or** if any `touches_paths` entries overlap (normalized, one is a path-prefix of the other, glob-aware). A claim that would conflict fails with `lock.contended` (include the holder task id) and `get_available_tasks` hides such tasks. Test the matrix.

#### 5.5 Leases, expiry & crash recovery
- Defaults: lease **30 min**, renewable, **max renewals** configurable (default 8), all via settings. `claim_task` → `{lease_id, fencing_token, expires_at}`; `renew_task_lock` extends from *now*, bounded by max renewals; `release_task` is explicit.
- **Sweeper:** a tokio interval task (default 15 s) calling `lease::sweep(now)`; the sweep is also invoked lazily at the start of `claim`/`get_available_tasks`. The sweeper body must be a plain function taking `Clock` so tests drive it deterministically with `FakeClock` (no sleeping in tests).
- On expiry: system `lease_expired` → task `pending`; **capture diagnostics**: if the worktree exists, `git add -A && git commit -m "WIP: lease expired (attempt N)"` on the task branch (so nothing is lost), record `head_commit`, `git diff --stat`, and last known agent log excerpt (if any was posted) into `task_attempts(id, task_id, attempt_no, agent_id, started_at, ended_at, end_reason, base_commit, head_commit, diagnostic_json)`. The next claimant **continues on the same branch/worktree** and receives the diagnostics in `get_task_context`.
- On Hub startup: run a recovery pass (expired leases reclaimed; orphaned worktrees reconciled vs DB; tasks stuck mid-transition detected and reported — never silently "fixed").

#### 5.6 Evidence & review (minimal, to make the state machine real)
Full evidence validation, anti-fake checks, hooks and reviewer routing are Phase 3. Phase 2 ships just enough:
- `evidence(id, task_id, attempt_id, agent_id, kind, payload_json/inline text (size-capped), checksum_sha256, created_at)` — **append-only** (triggers as with audit). Corrections = new records.
- `trait EvidenceValidator` with a Phase 2 `StructuralEvidenceValidator`: passes only if, for **every** `required_evidence` entry on the task, ≥1 evidence record of that `kind` exists for the current attempt. Otherwise returns a specific error listing missing kinds → `validation_failed`. (A prose claim with no evidence record can therefore never advance a task — add a test named `fake_completion_is_rejected`.)
- Review queue: tasks in `in_review`. `post_review{task_id, approved, feedback, inspected_evidence:[{id, checksum}]}` — Hub verifies reviewer eligibility (tier ≥ `reviewer`, ≠ author of any attempt), that the inspected ids/checksums equal the **latest** evidence set, then applies `approve`/`reject`. Reviews stored in `reviews(id, task_id, reviewer_agent_id, decision, feedback, inspected_json, created_at)` (append-only).
- **Rejection loop:** at `rejection_count >= threshold` (setting, default 3) → task `blocked` with `block_reason='escalated'` and an `escalations(id, task_id, level, status, created_at, resolved_at, resolution)` row (`level='leader'`). Leader routing is Phase 3/4; in Phase 2 a **Human** can resolve (`escalation_resolve(id, action: reset_counter | reassign | amend_feedback | cancel_hold)`) and resume.

#### 5.7 Cost guardrails
- Tables: `price_table(provider, model, input_micro_usd_per_mtok, output_micro_usd_per_mtok, cached_input_micro_usd_per_mtok NULL, effective_from)`, `usage_events(id, project_id, stage_id, task_id, agent_id, provider, model, input_tokens, output_tokens, cached_tokens, cost_micro_usd, source, created_at)` (append-only), `budgets(id, scope CHECK IN ('task','stage','project'), scope_id, token_limit NULL, cost_limit_micro_usd NULL, warn_threshold_pct DEFAULT 80, over_limit_action CHECK IN ('pause_task','pause_project','notify'))` with workspace-level **defaults** from settings applied when a plan is locked.
- `record_usage(...)` computes cost from the price table (explicit `cost_micro_usd` override allowed for providers that report it) and runs `CostGuard::evaluate` **inside the same tx** against all applicable budgets (task, its stage, project). Crossing `warn_threshold_pct` → emit `budget.warning` once per (budget, threshold) (idempotent). Reaching 100% → apply `over_limit_action`: pause the task (`blocked: budget`), pause the project (`projects.status='paused'`, all non-terminal tasks `blocked`), or notify only. Everything audited.
- `claim_task` preflight refuses with `budget.exhausted` / `project.paused`. Humans raise limits (`budget_set`) and `resume`.
- Ship a seeded default price table (a few current mainstream models; clearly marked as editable/estimates) and a `price_table_set` command.

#### 5.8 Minimal agent registry
`agents(id, name, provider, model, tier, declared_capabilities_json, trust_state DEFAULT 'unverified', token_hash, status, last_seen_at, created_at)`. Human issues an agent token from the UI (`agent_token_issue(name, tier, ...)` → returns plaintext **once**; store only a hash (argon2/sha256-with-salt; document), plaintext never logged/audited). `agent_token_revoke`, `agent_list`. Capability *probing* and trust transitions are Phase 4; Phase 2 only stores declared capabilities and checks `required_capabilities ⊆ declared` plus tier ordering (`leader ≥ reviewer ≥ specialist ≥ worker`) at claim.

#### 5.9 Minimal MCP server (stub, real plumbing)
- `rmcp` Streamable-HTTP server bound to **`127.0.0.1` only**, port from settings (default: pick a free port and persist it; show in UI). Auth: `Authorization: Bearer <agent token>`; reject missing/revoked tokens before any tool runs; also validate `Origin`/`Host` to mitigate DNS-rebinding. Rate-limit lightly. Server start/stop controllable from the app (and auto-start with the Hub).
- Tools (names from `hierarchy.md` §10, thin wrappers over the **same** service functions Tauri commands use — one code path, no logic in the MCP layer): `register_agent`, `get_project_state`, `get_available_tasks`, `get_task_context` (task def, dependency states, latest diagnostics, worktree path, rejection feedback, relevant lessons = empty list for now), `claim_task`, `renew_task_lock`, `release_task`, `post_evidence`, `request_review`, `get_review_queue`, `post_review`.
- **One deliberate addition:** `report_usage` (so cost guard is exercisable before Phase 4 adds real telemetry). Mark it in `ui-contract.md` as a Phase 2 addition.
- Each tool: JSON-schema'd input, typed errors mapped to stable codes (`lease.stale`, `lock.contended`, `state.illegal_transition`, …), and an audit row with `actor_type='agent'`.
- **Not in this phase:** memory/messaging/capability/hook tools (`query_memory`, `send_message`, `check_hooks`, …), stdio bridge, SSE, tier-aware smart routing, probes.
- **Acceptance:** an integration test spawns the server on an ephemeral port and drives a full task lifecycle with an `rmcp` *client* (worker claims → posts evidence → reviewer agent approves → merge → dependent task unlocks), plus negative tests (self-review rejected, zombie lease, missing token, contended lock). Also document how to connect with MCP Inspector or a generic client config in `.docs/mcp-dev.md`.

### 6. Phase 2 work packages (in order)

| WP | Deliverable | Key tests |
| :-- | :-- | :-- |
| **P2-1** | Migration `0002`: plan, stages, phases, tasks, deps, transitions, attempts, evidence, reviews, escalations, agents; immutability + append-only triggers | trigger tests (locked plan edit aborts; evidence/review UPDATE/DELETE aborts) |
| **P2-2** | `PlanDraft` schema, importer, validator, `plan_lock`, `project_create` + git repo validation, `.docs/plan-schema.md` + fixture | validator rejects: no evidence req, cycle, missing exit criteria, dangling dep; lock freezes definitional cols |
| **P2-3** | `state/` pure transition fn + full matrix + proptest; `apply_event` choke point; stage/phase advancement; `task_transitions` | matrix; "state only changes with a transition row"; stage advance rules incl. blocked task prevents advance |
| **P2-4** | Agents registry + token issue/revoke/hash; `authorize()` | token plaintext never in logs/audit/DB |
| **P2-5** | Leases: claim/renew/release, fencing tokens, expiry sweeper (+`FakeClock`), attempts/diagnostics, startup recovery | zombie-agent race; renewal cap; expiry→pending with WIP commit |
| **P2-6** | Git layer: version check, integration branch+worktree, task worktree create/remove, containment-checked cleanup, per-repo mutex | real-git integration tests in `tempfile` repos (incl. dirty user checkout untouched, spaces/unicode in paths) |
| **P2-7** | Merge gate + conflict path + `task.merged` event with changed files; dependents unlock only after `merged` | two parallel tasks editing same file → conflict path; non-conflicting parallel merges succeed |
| **P2-8** | Resource/path locks and `get_available_tasks` filtering | overlap matrix (key equal, prefix, glob, disjoint) |
| **P2-9** | Evidence store + structural validator + review flow + rejection-loop escalation + human resolve | `fake_completion_is_rejected`; self-review blocked; stale checksum review rejected; 3rd rejection escalates |
| **P2-10** | Cost: price table, `record_usage`, budgets, guard, pause/resume, claim preflight | thresholds fire once; per-task/stage/project scopes; integer math (no float) |
| **P2-11** | MCP stub server + `report_usage` + auth + Origin checks | full-lifecycle client integration test + negatives |
| **P2-12** | Tauri commands + typed events + `lib/hub` wrappers + extended dev page (plan tree, task table with state/lease countdown, transition history, cost meters, force-release, resume, escalation resolve, agent token issue) | manual script in `.docs/ui-contract.md` |
| **P2-13** | Hardening: failure injection (kill mid-merge, DB busy, git missing, keychain denied), perf sanity (10k tasks plan import + `get_available_tasks` < 50 ms), docs | see DoD |

### 7. Phase 2 Definition of Done
- [ ] A fixture plan imports, locks, and a simulated worker+reviewer (via MCP client) completes a stage end-to-end, producing merged commits on the integration branch only.
- [ ] Illegal transitions, self-approval, stale-lease writes, contended locks, and over-budget claims are all rejected with stable error codes.
- [ ] Zombie/expired agents never corrupt state; partial work is preserved as a WIP commit and handed to the next claimant.
- [ ] Parallel tasks never share a worktree; the user's own checkout is never modified (assert in tests).
- [ ] Cost guard warns once at threshold and pauses at limit; humans can resume.
- [ ] Every mutation has an audit row written in the same transaction; `verify_chain` is still ok after the full integration test.
- [ ] No state-changing code path exists outside `apply_event`.
- [ ] fmt/clippy/test green on Windows (primary target); note any non-Windows gaps in `decisions.md`.
- [ ] `.docs/ui-contract.md`, `.docs/plan-schema.md`, `.docs/mcp-dev.md`, `.docs/decisions.md` complete.

---

## 8. Deliverable: `.docs/ui-contract.md` (the bridge to the Aurer design)

Maintain this as you go. For **every** Tauri command and event, document:
1. Name, args, return DTO (link to generated TS type), error codes.
2. Which existing/planned screen would consume it (map to `hierarchy.md` §11: Workspace Home, Spec Studio, Project Dashboard, Task Board, Group Chat, Evidence Vault, Audit Log, Settings modal, System Canvas) and **what UI element is needed** (e.g. "Task Board card needs: state chip, lease countdown, rejection counter, block-reason badge, assigned agent, merge-status icon").
3. Fields the UI must display that are not in the current mock, and settings from `.docs/settings.md` that now have a real backing key (list the exact `settings.key` strings).
4. Loading / empty / error states the backend can produce.

**Event envelope** (single Tauri channel `hub://event`): `{ seq, ts, kind, workspace_id?, project_id?, entity: {type,id}, data }`, kinds such as `workspace.created`, `task.transition`, `task.lease_expired`, `task.merged`, `task.conflict`, `budget.warning`, `budget.paused`, `escalation.opened`, `audit.appended`, `mcp.status`. Events are best-effort notifications; the DB is authoritative — document a `resync` pattern (UI refetches on reconnect / `seq` gap).

---

## 9. Explicit non-goals (do NOT build)
WebGL2 canvas/renderer/indexer; spec ingestion engine & clarifying Q&A; hook engine; anti-fake content analysis beyond §5.6; capability probing/trust transitions; memory engine & group chat router; RBAC enforcement, OIDC/SAML, app-lock UI; policy packs, installers, update channels; embedded browser; code execution simulation; any cloud/network service beyond the loopback MCP listener; redesign of existing UI.

## 10. Reporting back
When finished (or blocked), reply with: work packages completed, test counts/results, decisions logged, deviations from this prompt (with reasons), known risks (esp. SQLCipher/Windows, keychain edge cases), and a punch-list of UI changes pulled from `ui-contract.md`.
