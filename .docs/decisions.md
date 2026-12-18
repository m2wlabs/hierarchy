# Decisions

Running log of minor implementation choices made while building Phases 1-2.
Each entry: date, decision, why. Security/data-integrity questions are escalated
to the owner instead of being decided here.

## P1-1 Workspace & crate scaffolding

- **Workspace root stays `src-tauri/`** with members `"."` and `"hub"`, resolver 3.
  The desktop shell crate keeps its name `hierarchy`; the Hub crate is
  `hierarchy-hub` (`src-tauri/hub`) and has no Tauri dependency so it can be
  tested headless.
- **Typed ids**: UUIDv7 newtypes (`WorkspaceId`, `ProjectId`, `TaskId`, ...) in
  `hub::ids`. UUIDv7 is time-sortable, which keeps audit/event ordering natural.
- **Time**: every component takes `hub::clock::Clock`. `SystemClock` is the only
  code that reads the OS clock; `FakeClock` drives tests deterministically.
- **Secrets**: sensitive values travel as `security::Secret<T>`, which formats
  and serializes as `***`. Nothing logs raw secrets.
- **Logging**: `tracing` with a daily-rolling file `hierarchy.log` under
  `<app_data_dir>/logs/` plus a console layer in debug builds. `RUST_LOG`
  overrides the default `info` filter.
- **Error surface**: `HubError` serializes as `{ code, message, retryable }` with
  stable `code` strings; codes are append-only and never renamed.

## P1-2 OS keychain secret store

- **keyring 4 is split into `keyring-core` + per-platform store crates**, so the
  Hub depends on `keyring-core` and (per target) `windows-native-keyring-store`,
  `apple-native-keyring-store` (feature `keychain`) or
  `zbus-secret-service-keyring-store`. This is the application path the crate
  authors document; the `keyring` umbrella crate is for the CLI sample.
- **Service name** for every entry is `com.hierarchy.app`. Well-known names:
  `db-master-key`, `vault-key` (reserved), `agent-token-signing` (reserved).
- **Master key**: 32 bytes from the OS CSPRNG (`getrandom`), stored hex-encoded
  (64 ASCII bytes). Far below Windows Credential Manager's ~2.5 KB credential
  limit; a `TooLong` error is still mapped to `keychain.unavailable` with the
  attribute and limit in the message.
- **Fail closed**: keychain unavailable/locked -> `keychain.unavailable`. A
  missing entry while a database exists -> `keychain.missing_key`, and a
  malformed entry -> `keychain.corrupt`. Neither case ever regenerates a key,
  because that would orphan existing data; recovery is a human decision.
- **Manual verification on Windows**: `cargo test -p hierarchy-hub --test
  keychain -- --ignored` writes a throwaway `throwaway-<uuid>` entry under
  service `com.hierarchy.app.test`, reads it back and deletes it. Verified
  passing on the development machine; the entry can be inspected in Windows
  Credential Manager while the test runs.
- `MemoryStore` is compiled only under `cfg(test)` or the `test-support`
  feature. It is never reachable in production builds.

## P1-3 Encrypted SQLite + migrations

- **SQLCipher build on Windows**: `rusqlite` with
  `bundled-sqlcipher-vendored-openssl`. The MSYS Perl on this machine is
  unusable for OpenSSL's Configure (it does not produce Windows paths), so a
  portable Strawberry Perl lives in the gitignored `src-tauri/.buildtools/`;
  `src-tauri/.cargo/config.toml` sets `OPENSSL_SRC_PERL` to it (relative path).
  Override by exporting your own `OPENSSL_SRC_PERL`/`PERL`. First build takes
  ~18 minutes (OpenSSL + SQLCipher); later builds are incremental. No
  unencrypted fallback exists.
- **Key handling**: raw 256-bit key, `PRAGMA key = "x'<hex>'"` (no KDF; the key
  is already random). The pragma string is never logged or attached to errors.
- **Pragmas**: `journal_mode=WAL`, `foreign_keys=ON`, `busy_timeout=5s`,
  `synchronous=NORMAL`.
- **Concurrency**: one `Mutex<Connection>` for reads and writes; every write is
  `BEGIN IMMEDIATE`. Simplest correct single-writer model for a desktop app and
  no SQLITE_BUSY races. Revisit if P2-13's perf sanity check says otherwise.
- **Migrations**: forward-only, embedded with `include_str!`, recorded in
  `schema_migrations(version, name, checksum, applied_at)`. Checksum is the
  SHA-256 of the migration SQL. A changed or unknown applied migration refuses
  startup (`db.migration_checksum`).
- **Pre-release rule**: until Phase 1 ships, migration `0001` may still be
  extended (P1-4 adds the rest of the Phase 1 schema). After that it is frozen.
- **Wrong key/corrupt file** is detected by the first query after `PRAGMA key`
  (`SQLITE_NOTADB` -> `db.wrong_key`); no panic, no file modification.

## P1-4 Phase 1 schema

- `workspaces.name` is `COLLATE NOCASE UNIQUE`; the service also trims and
  length-checks before insert.
- `settings` keeps `scope_id NULL` for computer scope as specified, but SQLite
  treats NULLs as distinct in a PRIMARY KEY, so a unique expression index
  `(scope, ifnull(scope_id,''), key)` enforces real uniqueness.
- `audit_log` deliberately has **no foreign keys** to workspaces/projects: the
  ledger must never fail to append or lose rows because an entity reference is
  gone. It is append-only by design (triggers in P1-5).
- `graph_nodes`/`graph_edges` use `ON DELETE RESTRICT`; deleting a node that is
  still a parent or still has edges fails with `graph.node_in_use`.
- Graph repository lives in `graph/repo.rs` and takes `&Connection`; a
  `&Transaction` derefs to it, so it composes with `Db::write`.

## P1-5 Audit log

- **Hash spec** (implemented in `audit/chain.rs`, pinned by a fixed vector):
  `hash = SHA-256( prev_hash_ascii || 0x00 || canonical_record_utf8 )`.
  `prev_hash_ascii` is the previous record's 64-char lowercase hex hash; genesis
  is 64 `0`s. `canonical_record_utf8` is compact JSON (no whitespace) of the
  fields in this exact order: `id, ts, actor_type, actor_id, action,
  entity_type, entity_id, workspace_id, project_id, payload`. Nullable fields
  serialize as `null`; `payload` is a parsed JSON value so object keys are
  sorted (serde_json default map). `seq` is excluded (SQLite assigns it).
- **Append**: reads the previous hash and inserts inside the caller's
  `BEGIN IMMEDIATE` transaction, so concurrent appends cannot fork the chain.
- **VerifyReport semantics**: `checked` counts rows examined including the
  first bad one; `first_bad_seq` is that row. Range verification seeds
  `prev_hash` from the record before `from_seq`, so linkage is checked too.
- **Append-only**: enforced by `BEFORE UPDATE`/`BEFORE DELETE` triggers
  (migration 0002), not just by API surface.
- **Redaction** is defence-in-depth, not a guarantee: payload keys containing
  token/secret/password/api_key/authorization/private_key/credential are
  replaced, as are string values with common key prefixes (`sk-`, `ghp_`,
  `xoxb-`, `AKIA`, `Bearer `, PEM private keys, compact JWTs). Secrets should
  still never be put into an audit payload.

## P1-6 Workspace service, settings & commands

- Services are free functions over `&Hub` (`workspace::create`, `settings::set`,
  ...) so the Tauri command layer and the MCP layer (Phase 2) share one code
  path. The Hub owns `Db`, `Clock`, `SecretStore`, `EventBus` and `data_dir`.
- Phase 1 has no agents yet, so workspace/settings mutations are audited as
  `actor_type = 'human'`. Phase 2 replaces this with the `Actor` model.
- The last opened workspace is stored at computer scope under
  `settings` key `current_workspace_id`.
- Setting **values are never audited** (only scope, scope id and key): values
  can be sensitive even though real secrets belong in the keychain.
- Workspace `root_path` is canonicalized, must be an existing directory, and
  must not be inside Hierarchy's own data directory.
- Tauri commands are thin `async` wrappers returning `HubError` (already
  serializable). DTOs live in `src-tauri/src/commands` and derive `TS`.
- `workspace_unarchive` exists in the service (tested) but has no Tauri command
  yet: the Phase 1 command list in the spec does not include it. Add it when the
  selector UI needs it.
- Events are published on the in-process `EventBus` after commit; forwarding to
  the `hub://event` Tauri channel is wired in P1-7.

## P1-7 Boot sequence & shell hardening

- **Boot order** (`src-tauri/src/boot.rs`): logging -> `app_data_dir` ->
  keychain -> encrypted DB + migrations -> audit chain tail (last 1,000 rows) ->
  `Hub` -> manage state -> start event forwarder -> show window. The window is
  configured `visible: false` and only shown after a successful boot; on
  failure it stays hidden and a native error dialog is shown, then `setup`
  returns the error.
- **Logging**: the old `tauri-plugin-log` was removed; the Hub's `tracing`
  pipeline (rolling file + console in debug) is the single logging path.
  `LogGuard` is deliberately leaked because `WorkerGuard` is not `Sync` and
  cannot be stored in Tauri state; it must live for the process lifetime.
- **CSP** (documented per directive in `tauri.conf.json`):
  - `default-src 'self'` - nothing loads from anywhere else by default.
  - `script-src 'self'` - only bundled scripts (Tauri adds nonces/hashes).
  - `style-src 'self' 'unsafe-inline'` - Next/Tailwind inject inline styles.
  - `img-src 'self' data: blob:` / `font-src 'self' data:` - assets only.
  - `connect-src 'self' ipc: http://ipc.localhost` - the Tauri IPC endpoint is
    the only network destination.
  - `object-src 'none'`, `base-uri 'self'`, `form-action 'self'`,
    `frame-ancestors 'none'` - no plugins, base hijacking, form exfiltration or
    framing.
  - `devCsp` adds `http://localhost:3000` and `ws://localhost:3000` (Next dev
    server + HMR) plus `'unsafe-eval'`/`'unsafe-inline'` for the dev toolchain.
- **Capabilities**: `core:default` only. The folder picker is invoked from Rust,
  so the frontend needs no `dialog` permission at all (and no fs/shell/sql/http
  plugins are exposed).
- **Single instance**: `tauri-plugin-single-instance` is registered first and
  focuses the existing window, so two Hub processes never share a database.

## P1-8 Frontend plumbing

- **Dev console routing**: `app/dev/hub/page.hub.tsx` is only a route when
  `NEXT_PUBLIC_HUB_DEV=1`, via `pageExtensions` in `next.config.ts`. With the
  flag off, `/dev/hub` is not exported at all (verified in the build route
  list). No product screen is touched.
- **Bindings**: ts-rs DTOs are exported by
  `src-tauri/tests/export_bindings.rs` into `lib/hub/bindings/` (checked in,
  regenerate with `bun run hub:bindings`). `i64` maps to `number` because all
  uses are timestamps/micro-USD below 2^53.
- **Naming**: command arguments are camelCase in JS (Tauri converts), DTO fields
  keep Rust snake_case as generated. The UI contract documents both.
- **ESLint** now ignores `src-tauri/**` (Rust build artifacts emitted JS files
  that eslint tried to parse).
- Turbopack's `.next` cache can go bad and make `next build` fail with bogus
  allocation errors; `rm -rf .next` fixes it. Noted for future builds.

## P2-1 Phase 2 schema

- The Phase 2 tables are migration `0003_phase2_core` (not `0002`): the audit
  append-only guards already took `0002`. Migration numbers are sequential,
  not tied to work-package labels.
- Guards live in the database, not only in Rust: locked-plan immutability for
  `plan_versions`, `stages`, `phases`, `tasks` and `task_dependencies`;
  `tasks.state` may only change when a matching `task_transitions` row was
  inserted first (`apply_event` does exactly that); `evidence` and `reviews`
  reject UPDATE/DELETE.
- `task_transitions.id` is an AUTOINCREMENT surrogate so "latest transition"
  is unambiguous.
- `agents` is created before `tasks` so `tasks.assigned_agent_id` can have a
  real FK.

## P2-2 Plan import & lock, project creation

- Plan ordinals are **positional** (array order), so "unique and contiguous"
  holds by construction; the JSON has no ordinal fields to validate.
- Task dependencies reference task `key`s (unique per plan), resolved after all
  tasks are inserted.
- `spec_hash` defaults to the SHA-256 of the draft JSON; an explicit value wins.
- Free-text stage criteria are display-only and force a manual human signoff
  (typed criteria: `all_phases_complete`, `no_blocked_tasks`,
  `all_tasks_have_evidence`, `manual_human_signoff`).
- `plan_lock` is human-only, supersedes the project's previous locked plan,
  sets `projects.current_plan_version_id` and activates the first stage.
- `project_create` canonicalizes to the git toplevel, validates the base
  branch resolves to a commit, and derives the slug from the name
  (`project.slug_taken` on collision).
- Git access is the system CLI only (D3): argument arrays, `GIT_TERMINAL_PROMPT=0`,
  no console window on Windows, structured `git.failed` errors.
- Constraint violations from SQLite now surface as `db.constraint` (with the
  trigger's message) instead of a generic internal error.

## P2-3 State machine

- `state::transitions::next(state, event, ctx)` is pure: no I/O, no clock.
  Guards (actor kind, version, dependencies, project status, tier,
  capabilities, lease holder, reviewer eligibility) live in `state/guards.rs`;
  `Hub::apply_event` is the only writer of `tasks.state`.
- Merge outcomes are same-state transitions (`approved -> approved`) so they
  are still recorded in `task_transitions` and audited.
- `budget_pause`/`project_pause`/`hold` are ignored on already `approved` or
  `blocked` tasks (they must not overwrite a block reason).
- Rejection threshold comes from the computer setting
  `agents.rejection_threshold` (default 3). The 3rd rejection blocks the task
  with `block_reason = 'escalated'` and `resume_to`.
- Stage advancement runs in the same transaction as the transition. Manual
  signoffs live in `stage_signoffs` (migration 0004); free-text criteria are
  display-only and require a signoff, like `manual_human_signoff`.
- `Actor { kind, id, tier, roles }` carries roles now; only `authorize()`
  enforces actor kind in Phase 2. Phase 8 drops RBAC into that one function.

## P2-4 Agent registry & tokens

- Token format: `hier_` + 64 hex chars (32 CSPRNG bytes). Returned once as
  `Secret<String>`.
- Stored form is `sha256$<salt hex>$<digest hex>` in `agents.token_hash`
  (per-token 16-byte salt, constant-time compare). Authentication scans active
  agents with a token and verifies each; with a handful of agents this is
  cheap and avoids a separate lookup index. A future phase can add a keyed
  index if the agent count grows.
- Revoking clears `token_hash`, sets `status='revoked'` and
  `trust_state='revoked'`; the agent row stays for history.
- `authenticate()` updates `last_seen_at` and returns the `Actor` (tier from
  the agent row). Phase 2 stores declared capabilities only; probing is Phase 4.

## P2-5 Leases, fencing & recovery

- A claim grants a lease (fencing token = per-task max + 1) and opens a
  `task_attempts` row inside the same transaction. Agent mutations
  (`start`, `post_evidence`, `release`) must present the fencing token;
  `validation_passed` releases the lease and closes the attempt.
- Error semantics: a caller that presents a token is fenced first
  (`lease.stale` for zombies), a caller with no token is holder-checked first
  (`lease.not_held` for foreign agents).
- `renew` is not a state transition: it extends `expires_at` from now, is
  capped by `agents.lease_max_renewals`, and is audited/evented separately
  (`task.lease_renewed` audit row in the same transaction; review round B7).
  Orphaned lease rows closed by the sweeper are audited as `lease.orphaned`.
  `audit::coverage_tests` calls every public mutating service function and
  asserts the audit count grows by at least one.
- An expired lease is stale immediately (`expires_at <= now`), even before the
  sweeper reclaims it: `renew`, `start`, `post_evidence` and agent `release`
  all return `lease.stale` in that window (review round B2).
- Settings keys: `agents.lease_duration_minutes` (30),
  `agents.lease_max_renewals` (8), `agents.lease_sweep_seconds` (15).
- `lease::sweep(hub, now)` is a plain deterministic function (tests drive it
  with `FakeClock`); the shell runs it on a tokio interval and claims sweep
  lazily first. Expiry commits uncommitted worktree work as
  `WIP: lease expired (attempt N)` and records head commit + diff stat in the
  attempt's diagnostics; the next claimant continues the same branch and gets
  a new attempt number.
- Startup recovery reports orphan worktrees and tasks whose stored state does
  not match their latest transition. It never deletes or "fixes" anything.
  Findings are also published as a `recovery.inconsistent_tasks` event for the
  UI and included in `db_integrity_check` (`inconsistent_tasks`, and `ok` is
  false when any exist) (review round B9).
- **Pausing a leased task** (`budget_pause`, `project_pause`, `hold` from
  `claimed`, `in_progress` or `evidence_posted`) releases its lease and locks,
  closes the attempt with `end_reason = 'paused'` (uncommitted work is saved as
  a WIP commit first, like lease expiry), clears the assignee and sets
  `resume_to = 'pending'`. The next claim starts a fresh attempt on the same
  branch. Pausing a task in review keeps its locks and resumes back to
  `in_review`. The sweeper only expires leases on working tasks and quietly
  closes orphaned lease rows, so it never logs the same warning every sweep
  (review round B3).

## P2-6 Git layer & worktrees

- Every git call goes through `git::cli::run`: argument arrays, no shell,
  `GIT_TERMINAL_PROMPT=0`, stdin null, hidden console on Windows, 120 s timeout
  with reader threads draining stdout/stderr.
- Per-repository locking uses a `std::sync::Mutex` (canonicalized repo path) held
  only around git commands. The git layer is synchronous and never holds the
  lock across an await, so an async mutex would add complexity for nothing.
- Branch names: `<prefix>integration/<slug>` and `<prefix>task-<task id>`,
  prefix from workspace setting `git.branch_prefix` (computer fallback),
  default `hierarchy/`.
- Integration worktree: `<app_data_dir>/worktrees/<project>/_integration`;
  task worktrees: `<app_data_dir>/worktrees/<project>/task-<task id>`.
- A task worktree is created at `start` (not claim), and only when the project
  has a repository: plan-only projects (tests) skip it. Fencing *and* the
  `claimed` state are pre-checked before any git work and re-checked inside the
  transaction, so a second `start` never touches git. `worktree_create` is
  strictly idempotent for a live worktree (no git command, no duplicate audit
  row). If the transaction fails after the worktree was created, the error is
  logged with the task id and recovery reports the orphan (review round B8).
- Removal canonicalizes the path and refuses anything outside the worktree
  root before deleting. Branch refs are always kept.

## P2-7 Merge gate

- Merge runs in the integration worktree under the repository lock. Pre-merge
  checks sit behind `trait MergeCheck`; Phase 2 ships `IntegrationClean` (the
  integration worktree must have no uncommitted changes). Phase 3 can add test
  runs and hooks without touching the merge code.
- Hub-authored merge commits and WIP commits use a fixed identity and run
  with `-c commit.gpgsign=false -c merge.verifySignatures=false
  -c core.hooksPath=<data_dir>/no-hooks` plus `--no-verify`, so the user's
  signing setup and repository hooks can never block or break them. The user's
  git config is never modified. A failed WIP `add`/`commit` is recorded in the
  attempt's `diagnostic_json` as `wipCommitError` instead of being ignored
  (review round B5).
- Success: `merge_ok` transition records the merge commit and
  `merge_status='merged'`, emits `task.merged` with `changedFiles` from
  `git diff --name-status <before>..<after>`, then removes the task worktree
  when `git.worktree_auto_cleanup` is true (default). Branch refs stay.
- Conflict: `git merge --abort`, `merge_conflict` transition back to
  `in_progress` (merge status `conflict`, block reason `merge_conflict`). The
  worktree is kept and the same agent gets a fresh lease (fencing token) to
  rebase and resubmit; re-review is required.
- Dependents unlock implicitly: the claim guard requires dependencies to be
  `approved` **and** `merged`.
- `task_diff` is capped at 256 KiB with an explicit truncation marker.

## P2-8 Resource/path locks

- Lock keys are namespaced in `resource_locks.lock_key`: `res:<lock key>` and
  `path:<normalized path>`, so a resource name can never collide with a path.
- Paths normalize to forward slashes, lowercase, no `./` or trailing slash
  (Windows is case-insensitive; normalizing everywhere is predictable). Two
  paths conflict when equal, when one is a path-component prefix of the other,
  or when a glob on either side matches the other (`globset`).
- Locks are acquired at claim tied to the lease clock (`expires_at` = lease
  expiry) and renewed together with the lease. When the task is submitted for
  review the lease ends and the locks become indefinite (`expires_at = NULL`):
  they stay held through `in_review` and `approved` until the merge succeeds.
  They are released on release, lease expiry while working, or successful
  merge. A rejected or merge-conflicted task gets a fresh lease and its locks
  are re-armed to that lease expiry. The lease sweeper still purges expired
  lock rows as a safety net. (Review round B1: locks used to keep the original
  claim expiry, so they could expire under a renewed lease or in review.)
- `available_tasks` filters to pending tasks with dependencies approved +
  merged, an active project, no contended lock, and (for agent callers) enough
  tier and declared capabilities.

## P2-9 Evidence, review & escalation

- Evidence payloads are capped at 64 KiB and stored as canonical compact JSON;
  the checksum is the SHA-256 of those exact bytes. Records are append-only
  (database triggers); corrections are new records.
- Fencing is checked before an evidence row is written, so a zombie agent
  cannot leave evidence behind. `post_evidence` then applies the
  `post_evidence` transition and runs the structural validator. A validation
  failure still keeps the (append-only) evidence, returns the task to
  `in_progress` and surfaces `evidence.invalid` with the missing kinds.
- `StructuralEvidenceValidator` only checks presence: every `required_evidence`
  kind needs at least one record on the latest attempt. Content/anti-fake
  analysis is Phase 3.
- `post_review` requires the inspected evidence ids+checksums to equal the
  latest evidence set exactly (`review.stale_evidence`). The review row is
  inserted by `apply_event` in the same transaction as the transition, so a
  rejected review (e.g. self-review) leaves no row.
- A rejection that does not escalate grants the worker a fresh lease and a new
  attempt so it can fix and resubmit. The third rejection blocks the task and
  opens a `leader`-level escalation in the same transaction.
- Human escalation actions: `reset_counter` (counter 0), `reassign` (unassign,
  resume to pending), `cancel_hold`, and `amend_feedback` (notes only, task
  stays blocked). Every action except `amend_feedback` resumes the task.
- Approval triggers the merge gate when the task has a branch. A merge failure
  does not undo the approval: `merge_status` becomes `failed`, the reason is
  stored in `tasks.merge_error` (migration 0007), and an audit row plus a
  `task.merge_failed` event are written. `merge_retry` (human-only) and startup
  recovery retry pending or failed merges. `merge_task` is crash-idempotent: if
  the task branch is already an ancestor of the integration head, the existing
  merge commit is recorded instead of re-merging (review round B4).

## P2-10 Cost guardrails

- Money is integer micro-USD (`i64`); cost = `tokens x micro_usd_per_mtok / 1e6`
  per component, floored, with `i128` intermediates. No floats anywhere.
- `usage_events` is append-only (database triggers). A cost can be
  provider-reported (`cost_micro_usd` override) or computed from the latest
  `price_table` row effective at `now`; an unknown model without an override is
  `price.missing`.
- The seeded price table is a set of **estimates** for current mainstream
  models, editable via `price_table_set` (a new row effective now).
- Budget alerts are idempotent per `(budget, threshold)`: the warning fires once
  at `warn_threshold_pct` (default 80) and once at 100%. Budgets have no period
  in Phase 2, so alerts do not reset automatically.
- Accounting and evaluation run in one transaction. Applying the over-limit
  action happens afterwards through `apply_event` (task pause) or an audited
  project update (project pause + `ProjectPause` for every non-terminal task),
  because task state has exactly one writer. `project_resume` (human) un-pauses
  and resumes the tasks blocked by the pause.
- **Enforcement is retryable** (review round B6): `budget_alerts.enforced_at`
  (migration 0008) is set only after the over-limit action succeeded (or is a
  no-op for `notify`). A failure is logged, audited as
  `budget.enforcement_failed`, returned in `UsageOutcome.enforcement_errors`,
  and the alert stays unenforced. The next `report_usage`, the next claim on
  the project (`retry_pending_enforcement`) or an explicit
  `retry_pending_enforcement` call retries it; success is audited as
  `budget.enforced`.
- Claim preflight rejects with `project.paused` or `budget.exhausted` before a
  lease is granted.
- **Paused projects do not merge** (review round B9): tasks already `approved`
  stay `approved` with `merge_status = 'pending'` (merges cannot be blocked by a
  project pause), and `merge_task` returns `project.paused` until the project is
  resumed. `project_resume` retries all pending or failed merges of the project
  after resuming it. Pausing a project blocks every non-`approved`, non-`blocked`
  task; approved tasks wait for the merge gate.
- Workspace-level default budgets are created when a plan is locked from
  `budgets.default_{task,stage,project}_cost_micro_usd`,
  `budgets.default_warn_threshold_pct` and `budgets.default_over_limit_action`.

## P2-11 Loopback MCP server

- The server lives in `hierarchy-hub` (`mcp/{mod,auth,tools}.rs`) using rmcp
  3.15 Streamable HTTP over axum. The Tauri shell now manages `Arc<Hub>` so
  the MCP server and the commands share one Hub (one DB mutex, one clock, one
  event bus). The server binds `127.0.0.1` only; the port comes from the
  computer setting `hub.port`, and an ephemeral port is persisted there when
  unset. It auto-starts during boot; `mcp_status` / `mcp_start` / `mcp_stop`
  allow manual control and `mcp.status` is published on every change.
- **Auth before tools:** an axum middleware checks Host/Origin, rate limit
  (240 req/min), then the `Authorization: Bearer <token>` header via
  `agents::authenticate`. Missing, malformed, unknown or revoked tokens get
  401 with `WWW-Authenticate: Bearer`; foreign origins/hosts get 403; excess
  requests get 429. Rejected requests never create an MCP session and never
  write tool audit rows. The authenticated agent is placed in the request
  extensions, which rmcp exposes to tool handlers through `http::request::Parts`.
- **Rate limiting is intentionally post-authentication only:** the 240 req/min
  per-agent limiter runs after the bearer token check. Tokens are 256-bit
  random values (`hier_` + 32 CSPRNG bytes), so unauthenticated brute force is
  infeasible; no separate per-IP failed-auth limiter is added.
- **Deviation — `register_agent`:** tokens are issued and revoked only by a
  human in the app; an authenticated MCP tool cannot mint tokens without
  breaking that rule. The tool therefore returns the calling agent's record
  and is documented in `mcp-dev.md`.
- **Deviation — `claim_task`:** the tool list has no `start_task`, so
  `claim_task` claims and immediately starts the task (lease, fencing token,
  worktree). If the start step fails the claim is compensated with a release
  (`reason = start_failed`) so no orphan claim remains.
- **`request_review`:** idempotent when the task is already `in_review`. If
  evidence was posted but validation/transition has not happened yet it checks
  the caller/fencing token and runs the same `validate_and_apply` path as
  `post_evidence`, returning `evidence.invalid` with missing kinds or
  `state.illegal_transition` otherwise.
- **`report_usage`** is exposed as a tool (Phase 2 addition) so agents can feed
  the cost guard; it wraps `cost::report_usage` with `source = "mcp"` by
  default.
- **Audit:** every tool invocation (success or failure) appends an
  `mcp.tool_called` audit row with `actor_type = 'agent'`, actor id = agent id
  and payload `{ tool, ok }`; mutating services also write their own agent
  rows. Tokens never appear in audit payloads or logs.
- **Server config:** rmcp Streamable HTTP with legacy session mode disabled
  and JSON responses enabled (`with_legacy_session_mode(false)`,
  `with_json_response(true)`), allowed hosts `127.0.0.1`, `localhost`, `[::1]`
  and the matching loopback origins.
- **Dependencies:** hub adds `rmcp` (server + streamable HTTP server),
  `axum`, `http`, `schemars`, `tokio-util`; dev-dependencies add the rmcp
  client transport with reqwest for the integration test.
- **Tauri wiring:** `boot::start` returns `Arc<Hub>`; all command signatures
  take `State<'_, Arc<Hub>>`; the lease sweeper resolves `Arc<Hub>` from
  Tauri state. `McpManager` is managed as `Arc<McpManager>` and auto-started
  in a spawned task.

### P2-12: Tauri commands, typed events, wrappers, dev console

- Commands stay thin: parsing and DTO conversion live in `src-tauri/src/commands/`,
  all reads/writes go through `hierarchy-hub` services. Three read-only hub
  helpers were added for the UI: `plan::tree`, `task::repo::{list_by_project,
  transitions}`, `escalation::list`, `cost::budget_usage_list`,
  `cost::price_table_rows`. None mutates state, so the audit-coverage rule is
  unaffected.
- `budget_set` accepts an optional id and generates `budget-<scope>-<scopeId>`
  when omitted (upsert is by scope + scope_id).
- `task_force_release` is a human `Release` event (`reason = force_release`),
  `task_resume` is a human `Resume`; both go through `apply_event` like every
  other transition. Review posting stays agent-only (MCP `post_review`), so
  there is no human `review_post` command.
- `report_usage` is exposed both as a Tauri command and an MCP tool; it is
  marked as a deliberate Phase 2 addition in `ui-contract.md`.
- TypeScript bindings are generated by `cargo test -p hierarchy --test
  export_bindings` (`bun run hub:bindings`); DTO fields are snake_case, command
  arguments are camelCase in JS (Tauri default).
- The dev console (`app/dev/hub/page.hub.tsx`) gained projects, plan tree,
  task table with lease countdown, history, force release, resume, merge retry,
  escalations, cost meters, usage report, budget entry, agent tokens and
  recovery. Product screens are untouched; `ui-contract.md` carries the full
  Phase 2 command/event contract and a manual verification script.

## P2-13 Hardening, performance and docs

- **Failure injection** (`hub/tests/hardening.rs`, `hub/tests/git_missing.rs`):
  - kill mid-merge: simulated by dropping the Hub after `git merge` succeeds
    but before `merge_ok` is recorded; a new Hub plus `lease::recover` records
    the existing merge commit exactly once, unlocks the dependent task and
    leaves the user checkout untouched;
  - DB busy: a second connection holds `BEGIN IMMEDIATE`; WAL reads still
    succeed, a write waits the 5 s busy timeout and returns retryable
    `db.locked`, and the same write succeeds after the lock is released;
  - keychain denied: a store that refuses reads and writes returns
    `keychain.unavailable` (not retryable) for both missing and existing
    databases and records zero write attempts;
  - git missing: a separate single-test binary runs with `git` removed from
    `PATH` and asserts the stable `git.unavailable` error instead of a panic.
- **Performance test** (`ten_thousand_tasks_import_and_available_tasks_under_50ms_during_merge`):
  opens the real SQLCipher file database in a tempdir via `open_file_hub`,
  imports and locks 1 stage / 100 phases x 100 tasks (10,000 pending tasks),
  checks `get_available_tasks` < 50 ms for anonymous and worker callers, then
  runs a real merge of task 0 in another thread and checks calls made while
  the merge is in flight are also < 50 ms. Two warm-up calls exclude first-touch
  process page faults and the page-cache refill after the workflow's
  task-transition writes; every timed call is asserted < 50 ms. The merge runs
  git outside the DB lock, and a git merge driver signals when the real merge
  is in flight and sleeps 3 s so the in-flight samples are deterministic.
- **Encrypted file DB performance:** the first file-DB run missed the 50 ms
  limit (idle samples 50-73 ms). Migration `0009_available_tasks_index` adds a
  partial covering index `tasks_pending_cover` on pending tasks, the connection
  page cache is raised to 16 MiB so decrypted index pages stay cached across
  task transitions, and `parse_canonical_uuid` uses a byte lookup table (the
  hot UUID parse loop dropped from ~7.5 ms to ~3.7 ms in the debug test build).
  The query plan now uses `SEARCH t USING COVERING INDEX tasks_pending_cover
  (phase_id=?)`. Final measurements over 8 runs (5 alone, 3 with all hardening
  tests in parallel), as per-run maxima: idle 11.1-20.1 ms, during merge
  14.3-21.0 ms; every timed call stayed below 50 ms.
- **`get_available_tasks` is a compact list**: `locks::available_tasks`
  returns `{ id, title, version }`; tier filtering, capability matching and
  dependency/lock filtering happen in SQL (capabilities use `'[]'` fast path
  or `json_each`, locks are only checked when an active holder exists). The
  SQL uses `CROSS JOIN` stage -> phase -> task so SQLite walks the ordered
  unique indexes without a temp B-tree, reads id/integer columns by reference,
  uses a stack-only canonical UUID parser and a `"[]"` JSON fast path. The MCP
  tool emits `{ id, title, state: "pending", version }`; agents call
  `get_task_context` for details. Documented in `mcp-dev.md`.
- **Stage advancement cost**: `state::advance::advance_in_tx` uses one grouped
  query for phase completion instead of one count query per phase. On a
  10k-task/100-phase plan every transition and merge writes far fewer queries,
  which shortens the DB write transaction that an in-flight merge holds.
- **Single `Mutex<Connection>` kept.** Merge/git work runs outside the DB lock,
  and the 10k-task reads stay under the 50 ms budget while a merge is in
  flight, so the simpler single-writer/serialized-reader model is retained for
  Phase 2. Revisit only if plan sizes or UI concurrency make it insufficient.
- **Non-Windows gap:** all checks ran on Windows (primary target). The Linux
  Secret Service and macOS Keychain backends, and non-Windows `PATH` removal in
  the git-missing test, were not exercised on this machine.

### Review round B1-B9 resolution

- **B1** fixed in `dd9f64c`: locks live until merge/release/expiry and renew
  extends them; proved by `locks::tests::{renew_extends_lease_and_locks,
  locks_are_held_through_review_until_merge,
  rejected_task_rearms_lock_expiry_with_new_lease}`.
- **B2** fixed in `a79b188`: expired-but-unswept leases are stale everywhere;
  proved by `state::tests::expired_but_unswept_lease_is_stale_everywhere`.
- **B3** fixed in `3ea0ac6`: pausing a working task releases lease, locks and
  attempt while in-review keeps locks; proved by
  `state::tests::{pausing_a_leased_task_releases_lease_locks_and_attempt,
  budget_pause_of_a_leased_task_releases_its_lease,
  pausing_a_task_in_review_keeps_its_locks}`.
- **B4** fixed in `22438e8`: merge failures are persisted and retryable and
  merges are crash-idempotent; proved by
  `git::merge::tests::{merge_failure_is_persisted_and_retryable,
  startup_recovery_retries_failed_merge_and_unlocks_dependents,
  crash_between_merge_and_transition_is_idempotent}`.
- **B5** fixed in `f6a961d`: Hub commits/merges ignore user signing and hooks
  and WIP commit failures are recorded; proved by
  `git::merge::tests::{hub_commits_and_merges_ignore_user_signing_and_hooks,
  wip_commit_failure_is_recorded_in_diagnostics}`.
- **B6** fixed in `d7f81c4`: failed budget enforcement is surfaced, audited and
  retryable; proved by
  `cost::guard::tests::{failed_enforcement_is_surfaced_audited_and_retried,
  pending_enforcement_can_be_retried_without_new_usage}`.
- **B7** fixed in `1a27215`: lease renewals write audit rows; proved by
  `audit::coverage_tests::every_mutating_service_function_writes_an_audit_row`
  and `state::tests::renewal_is_bounded_and_fenced`.
- **B8** fixed in `1c42124`: start checks state before git work and worktree
  creation is idempotent; proved by
  `git::merge::tests::second_start_and_repeated_worktree_create_are_idempotent`.
- **B9** fixed in `1c42124`: paused projects defer merges and recovery
  findings are surfaced; proved by
  `git::merge::tests::paused_project_defers_merge_until_resume` and
  `state::tests::recovery_reports_inconsistent_tasks_and_publishes_an_event`.

### Blocking calls off the async runtime

- **Tauri commands, MCP dispatch and MCP auth run on the blocking pool:**
  `hierarchy_hub::blocking` wraps `tokio::task::spawn_blocking` and maps
  `JoinError` to `HubError::internal`; `commands::hub_blocking` is the single
  helper for every Hub-touching Tauri command, `mcp::tools` runs dispatch plus
  audit recording inside it, and `mcp::auth::middleware` runs the token check
  inside it. `McpManager` settings reads/writes and the lease sweeper use the
  same helper. Behavior and error codes are unchanged. Proved by
  `mcp::slow_merge_does_not_block_other_mcp_clients_or_the_db_lock` (a git
  merge driver sleeps 3 s; a second client's `get_available_tasks` and a direct
  DB read both answer promptly while the merge is in flight) and
  `tests::blocking_maps_join_errors_to_internal`.

## Phase 3

- **D11 Rule-based only.** Evidence validation, anti-fake checks, hooks, review
  routing and the escalation ladder are deterministic Rust. No LLM calls, no
  embeddings, no network calls. Findings use stable codes; every validation run
  is stored in append-only `validation_runs`. A failed validation closes the
  attempt (`validation_failed`) and the next post starts a fresh attempt, so
  rejected evidence is never re-validated; reusing a checksum from an earlier
  rejected attempt is caught by replay detection (`evidence.replayed`).
- **D12 No scripts in hooks.** Hooks are declarative rules only: `secret_scan`,
  `path_guard`, `forbidden_pattern`, `max_diff_size`, `required_file_changed`,
  `require_evidence_kind`, `import_boundary`. Params are schema-validated
  (`hook_rule_schema`), regexes are length/complexity bounded, hook evaluation
  has a wall-clock budget (`hooks.evaluation_budget_ms`, default 500 ms; over
  budget becomes `hook.timeout` blocked). Boundaries: `before_claim`,
  `before_complete`, `before_review`, `after_complete` (non-blocking actions
  only). Scopes: global, plan, project, stage, phase, task (union, most
  specific first). `before_claim` rejects with `hook.blocked`;
  `before_complete`/`before_review` blocks drive `validation_failed` with
  findings. `hook_runs` is append-only; hooks are never deleted (disable or
  update with a new version). Waivers live in append-only `policy_exceptions`,
  require a non-empty reason and are human-only (leaders cannot waive).
- **D13 Reviewer independence and policy.** Default policy `min_tier=leader`,
  no allowlist/pin/capabilities, `require_human_approval=false`,
  `approvals_required=1` (1..5). Self-review is blocked for every attempt and
  for every review row; a reviewer who already approved the current request
  is not eligible again. Policy is stored per scope (workspace/project/stage/
  phase/task, most specific wins), validated and snapshotted into
  `review_requests`. Review leases have 30-minute default duration
  (`review.lease_minutes`), fencing tokens, and are released on decision,
  reassignment, pin change or expiry. Expired leases return to the queue; three
  expired leases open a human-level `review_lease_abandoned` escalation. Humans
  alone set policy, pin/reassign reviewers and decide reviews (`human_decide`
  records `actor_type='human'`).
- **D14 Escalation ladder.** Leader-level escalations get a 60-minute default
  deadline (`escalation.leader_timeout_minutes`); `sweep_escalations` moves
  overdue ones to the human level and audits `escalation.level_changed`.
  `no_eligible_reviewer`, `review_lease_abandoned` and a repeated reason after
  a previously resolved leader escalation go straight to a human. Validation
  failures open `validation_failure_loop` at `agents.validation_failure_threshold`
  (default 5). Leader actions (`send_back_with_guidance`, `reassign`,
  `request_human`) are accepted over MCP for the assigned leader; guidance is
  stored in `task_guidance` and shown in `get_task_context`. Internal Resume
  transitions from leader actions run as the system actor after the action was
  authorized. Leaders cannot approve tasks or waive hooks.
- **D15 Human-only actions and sovereignty.** Plan edits/locks, waivers,
  review policy/pin/reassign/human decision, project pause, vault export and
  `project.verify_command` are human-only (enforced in the Hub service, not in
  the UI). `project_reveal` opens the project root through
  `tauri-plugin-opener` with no path argument, so it cannot reveal arbitrary
  files.
- **D16 Optional verify command.** Project setting `project.verify_command` is
  an argv list of strings; anything else is `input.invalid`. It runs with no
  shell, a scrubbed environment (only PATH/HOME/SystemRoot/TMP/LANG/COMSPEC
  style variables), stdout/stderr drained on reader threads, in the task
  worktree, with timeout `project.verify_command_timeout_seconds` (default
  120 s, clamped 1..3600). Non-zero exit, spawn failure or timeout is
  `merge_check_failed`; the task returns to `in_progress` with a fresh lease
  and the worker can fix and resubmit. Agent-authored diff/task content never
  supplies or alters the command.
- **D17 Encrypted evidence vault.** Blobs live at
  `<data_dir>/vault/<sha256[0..2]>/<sha256>` (SHA-256 of plaintext), encrypted
  with AES-256-GCM using the 32-byte `vault-key` keychain secret (hex, created
  on first use; fail closed). Each write uses a fresh 96-bit nonce stored as
  the first 12 bytes; writes are tmp file + fsync + rename; reads decrypt,
  verify the checksum and return `vault.corrupt` on any mismatch. `vault_verify`
  scans blobs and artifact rows for missing/corrupt entries and publishes
  `vault.integrity_failed`. Evidence payloads are redacted before display.
  Defaults: artifact 5 MiB (`evidence.max_artifact_bytes`), screenshot 5 MiB /
  200x200 (`evidence.min_screenshot_dimension`, flat colour rejected), log
  256 KiB (`evidence.max_log_bytes`), 100 items per task
  (`evidence.max_items_per_task`).
- **D18 Active UI context and Next.js build.** Active workspace/project ids are
  persisted with `settings_get`/`settings_set` at computer scope
  (`ui.active_workspace_id`, `ui.active_project_id`), not localStorage. The
  production build script is `next build --webpack`: Turbopack exited with
  status 9 (`memory allocation ... failed`) on the development machine even
  with free RAM, while webpack completes the static export reliably. Shiki is
  loaded through fine-grained dynamic imports (`shiki/core`,
  `shiki/engine/javascript`, `shiki/langs/diff.mjs`,
  `shiki/themes/github-dark.mjs`) to keep the client bundle small.
- **Claim lexicon** (`CLAIM_LEXICON` in `evidence/validate.rs`):
  `test_output` required for "tests pass", "all tests pass", "tests are
  passing", "all green", "all tests green", "test suite passes", "tests
  succeeded"; `command_result` required for "builds successfully", "build
  succeeds", "build passes", "compiles cleanly", "build is green", "lint
  passes", "lint is clean"; `screenshot` required for "ui complete", "ui is
  complete", "ui is done", "screenshot attached", "screenshots attached".
  Negations ("not ", "n't", "never ") within the preceding 12 characters are
  ignored. A claim whose required kind is present but failed validation is also
  `evidence.claim_unbacked`.
- **Other Phase 3 settings:** `agents.validation_failure_threshold` (5),
  `review.lease_minutes` (30), `escalation.leader_timeout_minutes` (60),
  `hooks.evaluation_budget_ms` (500), `evidence.max_screenshot_bytes`,
  `evidence.min_screenshot_dimension`, `evidence.max_log_bytes`,
  `evidence.max_items_per_task`, plus `project.verify_command` /
  `project.verify_command_timeout_seconds` above.
- **Performance:** `validation_and_hooks_for_2000_line_diff_under_500ms_on_encrypted_file_db`
  parses a 2,000-line unified diff, validates a `file_diff` record and runs
  two blocking hook boundaries (secret scan + forbidden pattern) against an
  encrypted file database, including `hook_runs` writes. Measured on this
  machine (debug test build): **28 ms** (budget 500 ms).
- **Merged error code:** verify-command and hook merge-check failures use
  `merge_check_failed` (documented in `ui-contract.md`); other merge failures
  stay `merge.failed`.

## P4-A Providers & tier routing

- **Chunked Keychain credential format:** `provider:<id>:cred` holds an index
  `HBC1 <generation> <count>`; chunks are `<name>#<gen>#<i>` with base64
  URL-safe payloads of <= 900 UTF-16 code units. Writes use a fresh generation
  and delete the previous generation after the new one is complete, so a
  partial write never corrupts the live credential. Credentials are JSON
  (`api_key` or OAuth token set) and never appear in SQLite, events, audit
  payloads or DTOs; summaries expose only `key_preview`/`account_label`.
- **Custom provider key requirement:** `CustomProviderInputDto.requires_key`
  maps to provider `kind` (`custom` = key required, `local` = no key).
  `local_only_safe` is computed from a loopback base URL (`localhost`,
  `127.0.0.1`, `::1`). Non-loopback custom URLs must be `https://`; plain
  `http://` is allowed only for loopback. Secret-looking custom header names
  are rejected; credentials belong in the API key field.
- **Local-only projects:** project-scope setting `project.local_only` (bool)
  makes the router fail closed with `provider.local_only_blocked` when no
  chain entry resolves to a loopback provider.
- **Transport auth:** API keys use `x-api-key` + `anthropic-version:
  2023-06-01` (Anthropic), `x-goog-api-key` (Gemini) or `Authorization:
  Bearer` (OpenAI-compatible); OAuth always uses Bearer. DPoP uses ES256 via
  pure-Rust `p256`; reqwest uses `native-tls` (no cmake/aws-lc-rs needed on
  this machine).
- **Price refresh:** `price_table_set` upserts on `(provider, model,
  effective_from)` so a same-millisecond discovery refresh updates the row
  instead of failing a UNIQUE constraint.
- **Async services:** async provider service functions take `Arc<Hub>` and
  wrap sync DB/keychain steps in `hierarchy_hub::blocking`; sync service
  functions are called from `commands::hub_blocking` in Tauri commands.
- **Tauri HTTP client:** the shell crate depends on `reqwest` directly
  (`json`, `form`, `native-tls`) to build the command HTTP client.
- **UI:** `ProvidersPanel` (Accounts, API keys, Custom endpoints, Local
  models) and `ModelPanel` (Main model, Tier models, Fallback models,
  Auxiliary models, Delegation; workspace/project scope toggle) are wired
  into `LiveSettingsPanel`; `HierarchySettingsPanel` provider/model overrides
  are live Selects fed by `provider_list` with an "Inherit tier default"
  option.

## P4-B Conversations, memory & terminal

- **Module layout:** chat, memory and terminal live in `hub/src/chat.rs`,
  `hub/src/memory.rs` and `hub/src/terminal.rs` (single-file modules with the
  same public services as the blueprint's directory layout). MCP tools and
  Tauri commands call these services; the Tauri command file is
  `src-tauri/src/commands/chat.rs` for all Track B commands.
- **Isolated context:** `build_agent_context` includes messages where
  `target_agent_id == agent`, `sender_id == agent`, or (`target_agent_id` is
  NULL and `sender_kind = 'human'`), plus a bounded shared-memory and task
  context. `list_messages` (UI and `get_messages`) always returns the full
  human-visible transcript.
- **Plain human sends:** `chat_send` without an explicit target or `@mention`
  keeps the message untargeted (so every agent sees it) and replies with the
  highest active tier (`default_agent`). Side Question uses an explicit
  provider/model override (`RouteContext.route_override`).
- **Memory kinds** match migration `0012`: `lesson`, `fix`,
  `failure_pattern`, `verified_solution`, `risk`, `architectural_decision`,
  `compliance_note`, `policy_exception`. FTS5 uses an external-content table
  `memory_fts` with insert/update/delete sync triggers; search ranks with
  `-bm25 + upvotes*0.75 + reuse*0.35 + scope_rank`. Redaction reuses
  `hooks::secrets::redact` plus email/phone/SSN regexes before every write.
- **Auto-extraction:** after an approved review, `post_review` extracts one
  project-scoped `lesson` (deduplicated per `task_id`) when workspace
  `memory.auto_extract` is true; failures log a warning and never fail the
  review.
- **Terminal:** runs in-process in the Hub crate with `tokio::process`, clean
  environment whitelist, `cwd = project.repo_path`, 120 s timeout, chunked
  `terminal.output` events (including an immediate `meta` started event with
  the run id for Stop), and audit rows `terminal.run`/`terminal.killed`.
  On Windows the whole process tree is killed with `taskkill /T /F` because
  `cmd.exe` can leave a child holding stdout open. Shells: `pwsh`,
  `powershell`, `cmd`, `bash`, `bun`.
- **Track B UI:** `New Conversation` creates a real `group_chat` and streams
  the first reply into `SessionWorkspace`; `LeftSidebar` lists project
  conversations; `SideQuestionPane` streams with a live model selector and
  promotes answers; `MemoryPage` adds FTS search, scope tabs, kind filter,
  add/upvote/promote; Settings > Memory & Context edits workspace settings
  (`memory.shared`, `memory.auto_extract`, `memory.user_profile`,
  `memory.budget_chars`). `TerminalPane` has multi-tab shells, command
  history, Clear/Stop and exit/duration readout.
- **Events & invalidation:** `chat.conversation_created`,
  `chat.message_created`, `chat.stream_delta`, `memory.created`,
  `memory.upvoted`, `memory.promoted`, `memory.deleted`, `terminal.output`.
  Invalidation prefixes: `chat.` -> conversations/messages/audit, `memory.` ->
  memory/audit, `terminal.` -> none (streamed directly).


## P4-C System Canvas (WebGL2) & Live Codebase Map

### Binding decisions C1-C12 (locked intent)

- **C1 One coordinate space, two graphs + overlay:** `graph_kind = 'blueprint'` (Architecture Plan) and `'live'` (Live Codebase Map) share world `(x, y, w, h)` coordinates. Mode bar switches Architecture Plan / Live Map / Overlay. In Overlay, blueprint boxes are dashed ghost shells, unmapped live boxes are dashed ghosts, mapped live boxes are solid.
- **C2 Authority & live co-design:** Blueprint is human-owned; draft accepts human edits, locked blueprint rejects structural writes (`canvas.plan_locked`) and routes changes through Change Orders. Live Map is written by Leaders/agents via Canvas MCP; Workers are read-only. Co-Design drawer uses Track A provider chat; agents edit through Canvas MCP tools and the UI refreshes on `graph.delta`.
- **C3 Hybrid freshness gate:** `sync_live_map` upserts file nodes for merged `changed_files` after `task.merged`; unmapped live Z2 files block phase completion through `ensure_phase_complete_allowed` with `HubError::CanvasUnmappedFiles` (`canvas.unmapped_files_remaining`).
- **C4 Always hard-block drift:** `ArchitectureDriftCheck` implements the Phase 3 `MergeCheck`; live writes rerun `run_drift_check`. Forbidden edges, boundary escapes and box climbs raise `HubError::ArchitectureDrift` and block merge/advance until fixed or resolved by a human-approved Change Order (which writes an immutable snapshot).
- **C5 Four semantic zoom levels:** `Z0 < 0.35`, `Z1 0.35-0.75`, `Z2 0.75-1.35`, `Z3 > 1.35`, shared by `lib/canvas/lod.ts` for node visibility and edge filtering.
- **C6 Auto lanes + pin-on-drag:** lanes `client -> edge -> api -> service -> worker -> data -> external` at 360px width / 120px gap; `autoLayout` is deterministic, preserves pinned nodes and packs children. Dragging a box calls `canvas_node_move_batch` with `pin=true`; `canvas_node_unpin` releases it.
- **C7 Orthogonal wires only, curved bends:** Hanan-grid A* router (`lib/canvas/orthogonalRouter.ts`) emits only horizontal/vertical segments with obstacle avoidance, distributed ports, quarter-circle analytical arcs (radius clamped to 45% of the shorter segment), arrowheads, and manual segment nudging persisted via `waypoints_json`.
- **C8 100% pure WebGL2 viewport:** `lib/canvas/webgl/{glUtils,gridProgram,boxProgram,wireProgram,atlasProgram,renderer}.ts` draw procedural dot grid, instanced SDF boxes/chrome, instanced wires/arcs/arrows and instanced atlas quads. Offscreen Canvas2D is only a text/icon raster upload source (`textTexture.ts`, `iconTexture.ts`). No DOM/SVG node cards, no 2D composite, no SVG in the viewport; React renders chrome, inspector, popovers, transient rename input and dialogs. `webglcontextlost`/`webglcontextrestored` reinitialize GL; missing WebGL2 shows an explicit fallback alert.
- **C9 Hybrid icon system:** offline core catalog + SQLite `icon_cache` + custom SVG upload with strict Rust sanitizer (script/foreignObject/on*/javascript:/external href stripped, 64 KB cap). Palette/monochrome flags flow into texture instancing.
- **C10 Brand aesthetic + dark blueprint:** light sheet `#F8F9F5`, dot grid `#E0E3D7`, ink `#001010`, highlight `#FDFFA1` / `#E8EC6A`, semantic status colors; dark blueprint toggle (`#071418` / `#10242A` / `#D8F3EC`). Flat glow-free borders.
- **C11 Clean status telemetry:** status-colored borders, compact agent dot, no pulsing animations or replay scrubber; selecting a node opens the Inspector with details and drift resolution.
- **C12 Interactive flow & path tracer:** `canvas_path_trace` (downstream/upstream/both) plus Tarjan SCC cycles, dead ends, orphans, unguarded entrypoints, hotspots and fan-in analysis; diagnostics render in the Trace panel with focus-node action and highlight visited nodes/wires.

### Implementation decisions & deviations

- **Migration `0013_system_canvas.sql`:** extends `graph_nodes`/`graph_edges`, adds immutable `graph_snapshots` (UPDATE/DELETE abort triggers), `graph_drift_violations`, `icon_cache`, plus an extra `graph_change_orders` table for pending/approved/rejected Change Orders (not in blueprint SQL).
- **Repo compatibility:** Phase 1 API (`NewGraphNode`, `NewGraphEdge`, `insert_node`, `insert_edge`) stays compatible; canvas uses `NewCanvasNode`/`NewCanvasEdge`/`NodePatch`/`EdgePatch` with `insert_canvas_node`/`insert_canvas_edge`.
- **Snapshots:** created in `plan::lock` via `graph::drift::create_plan_snapshot` and on Change Order approval.
- **MCP tools (9):** `canvas_get_graph`, `canvas_get_unmapped`, `canvas_search_icons`, `canvas_upsert_nodes`, `canvas_upsert_edges`, `canvas_sync_live_map`, `canvas_trace_path`, `canvas_check_drift`, `canvas_propose_change_order`. Guards live in `graph::service`: Workers read-only; Leaders own live map; draft blueprint editable by human or chosen AI only while unlocked.
- **Deviation - offline icon pack size:** curated offline core pack is ~100 icons (not ~1,500). It covers the 7 categories with aliases and search ranking; expanding the icon set is follow-up data work.
- **Deviation - online Iconify fetch:** no live Iconify HTTP call is made; `allow_online` is accepted but ignored. `cache_iconify_icon` and cache reads exist for a future fetch path; custom SVG upload works offline.
- **Deviation - AI Co-Design wiring:** the drawer uses Track A providers through a real project conversation/chat send. Automatic provider-side Canvas MCP tool execution is not implemented in this slice; draft edits arrive when a connected agent calls Canvas MCP tools and trigger `graph.delta`.
- **Deviation - Canvas UI chrome:** implemented as full-height `CanvasPage` with mode bar, floating left tool rail (Select, Pan, Add System Box, Connect, Path Trace, zoom, Fit), bottom hint, path-trace/icon-picker/AI-drawer overlays, and a right Inspector column with inline Drift section. The blueprint's separate 340px right-pane tabs (`Inspector | Drift | Trace | Co-Design`) and `Open Fix Task` button are collapsed into Inspector + Change Order flow (only "Resolve via Change Order" is wired).
- **Deviation - benchmark environment:** a real GPU frame cannot be measured in headless Vitest/jsdom. `lib/canvas/benchmark.test.ts` measures CPU frame work (auto-layout, spatial index, box instance packing, wire geometry and 17-float wire instance packing) for 5,000 nodes + 8,000 edges. Recorded run: **109.4 ms** (Node/Vitest on this machine; not GPU frame time). The `< 16.6 ms/frame` GPU target is **not verified**; it needs a WebGL2-capable desktop run.
