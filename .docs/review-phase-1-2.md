# Review — Phases 1 & 2 (as built) + Fix Prompt

Reviewed against `.docs/build-prompt-phase-1-2.md` at commit `4f9affa`.

## Verdict

**Phase 1: complete and solid. Phase 2: about 75% done.** Engineering quality of what exists is high (pure transition table with proptest, single `apply_event` choke point, DB-enforced invariants, fencing tokens, hash-chained audit).

Verified by running: `cargo fmt --check` ✅ · `cargo clippy --workspace --all-targets -D warnings` ✅ · `cargo test --workspace` ✅ (152 passed, 1 ignored real-keychain test) · `tsc --noEmit` ✅ · `bun run lint` ✅.

## A. Work that was never done (spec says required)

| WP | Status | Evidence |
| :-- | :-- | :-- |
| **P2-11 MCP server** | **Not started** | No `rmcp`/`axum` in any `Cargo.toml`; no `hub/src/mcp/`; no `.docs/mcp-dev.md`. `report_usage` exists only as a Rust fn. |
| **P2-12 Tauri commands + UI plumbing** | **Not started** | `invoke_handler` in `src-tauri/src/lib.rs` registers only Phase 1 commands (workspace/settings/audit/db_integrity). No commands for project, plan, task, lease, git, evidence/review, escalation, cost/budget/price, agents/tokens. `lib/hub/bindings` has only 5 Phase 1 DTOs. Dev page has no Phase 2 controls. Phase 2 events (`task.transition`, `task.merged`, `budget.warning` …) are emitted by the Hub but nothing in the UI contract describes them. |
| **P2-13 Hardening** | **Not started** | No failure-injection tests (kill mid-merge, DB busy, git missing, keychain denied), no 10k-task perf test (`get_available_tasks` < 50 ms). Decision log itself says the single `Mutex<Connection>` is to be revisited by P2-13. |
| **Docs** | Partial | `.docs/ui-contract.md` only documents Phase 1. `.docs/mcp-dev.md` missing. `decisions.md` has entries only through P2-10. |

## B. Bugs / spec violations in what *was* built (fix these first)

Ordered by severity. File paths relative to `src-tauri/hub/src/`.

### B1 (High) Resource locks expire while the task is still live → serialization guarantee broken

**Resolved** in commit `dd9f64c`; proved by `locks::tests::{renew_extends_lease_and_locks, locks_are_held_through_review_until_merge, rejected_task_rearms_lock_expiry_with_new_lease}`.
`state/machine.rs` acquires locks with `expires_at = lease expiry` (Claim arm). But:
- `lease::renew` (`lease/mod.rs`) only updates `leases`, **never `resource_locks.expires_at`**, so after the original 30 min the lock is purged by `sweep` → `locks::purge_expired_in_tx` even though the lease was renewed and the agent is still working.
- `ValidationPassed` releases the lease but the lock row keeps the old `expires_at`. A task waiting in `in_review`/`approved` (pending merge) for longer than the lease loses its locks, so another task touching `db-migrations` or an overlapping path can be claimed. The spec says locks are held until **approved + merged**, released, or expired lease.
- **Fix:** locks must not have a time-based expiry independent of the lease. Either (a) lock rows have `expires_at = NULL` once the task leaves `claimed/in_progress` (held until `merge_ok`/release/lease-expiry-while-working), and `renew` extends lock expiry alongside the lease, or (b) drop `expires_at` and release locks only in the explicit events (`release`, `lease_expired`, `merge_ok`, hold/cancel). Add tests: renew extends locks; a task in `in_review` for > lease duration still blocks an overlapping claim; lock released only after merge.

### B2 (High) Expired-but-unswept leases still authorize writes (zombie window)

**Resolved** in commit `a79b188`; proved by `state::tests::expired_but_unswept_lease_is_stale_everywhere`.
`state/machine.rs::ensure_fencing_token` and `lease::renew` only compare the token with the active lease; neither checks `expires_at <= now`. Between expiry and the next sweep (15 s default, or longer if the app is busy/asleep) the zombie agent can `post_evidence`, `start`, `release`, and **`renew` (resurrecting its own lease)**. Spec §5.5: expired lease ⇒ stale.
- **Fix:** treat `expires_at <= now` as `lease.stale` in `ensure_fencing_token` and in `renew`. Add FakeClock tests: advance past expiry without calling `sweep`, then assert `post_evidence`, `renew`, `start`, `release` all fail with `lease.stale`.

### B3 (High) Pausing a task with a live lease leaves lease + locks dangling

**Resolved** in commit `3ea0ac6`; proved by `state::tests::{pausing_a_leased_task_releases_lease_locks_and_attempt, budget_pause_of_a_leased_task_releases_its_lease, pausing_a_task_in_review_keeps_its_locks}`.
`state/transitions.rs`: `BudgetPause | ProjectPause | Hold` are allowed from `claimed`/`in_progress`, but the `apply_event` arms for those events don't release or suspend the lease or locks. Consequences: (1) the sweeper later tries `LeaseExpired` on a `blocked` task → `IllegalTransition`, logged as "lease expiry skipped" on **every sweep forever**; (2) the lease/locks stay held while blocked; (3) on `resume` the agent comes back holding an expired lease (see B2).
- **Fix (pick and document):** on pause of a leased task, suspend the lease (stop the clock: record remaining time, extend by pause duration on resume) **or** release lease + locks + close attempt and resume to `pending` (simpler; keeps WIP via `capture_diagnostics`). Make the sweeper skip/handle non-leaseable states without log spam. Test: pause mid-lease → sweep N times → no warnings, lease/locks consistent → resume → agent can or cannot continue per the chosen design.

### B4 (High) Merge failure after approval is silently swallowed; there is no retry path

**Resolved** in commit `22438e8`; proved by `git::merge::tests::{merge_failure_is_persisted_and_retryable, startup_recovery_retries_failed_merge_and_unlocks_dependents, crash_between_merge_and_transition_is_idempotent}`.
`review/mod.rs::post_review` logs `merge gate failed after approval` and returns success. The decision log says "it can be retried", but nothing calls `merge_approved_task` again: no sweeper hook, no startup recovery, no command/MCP tool. The task stays `approved` + `merge_status=pending` forever, so **its dependents never unlock** and the stage never completes.
- **Fix:** (1) persist a failure marker (`merge_status='failed'` + reason, audit row, `task.merge_failed` event); (2) add `merge_retry(task_id)` (human command + also attempted by startup `recover`); (3) make `merge_task` crash-idempotent: if the task branch is already an ancestor of the integration head (`git merge-base --is-ancestor`), record the existing merge commit instead of re-merging / reporting "Already up to date" with a wrong `merge_commit`. Test: kill between git merge and `merge_ok` → recovery completes it exactly once.

### B5 (Medium) Hub-authored commits can fail or hang because of the user's git config / repo hooks

**Resolved** in commit `f6a961d`; proved by `git::merge::tests::{hub_commits_and_merges_ignore_user_signing_and_hooks, wip_commit_failure_is_recorded_in_diagnostics}`.
`git/merge.rs` merge and `lease/sweeper.rs::capture_diagnostics` WIP commit run in repos where the user may have `commit.gpgsign=true` (pinentry prompt/failure), `core.hooksPath`/pre-commit/commit-msg hooks (the project's own `.githooks/commit-msg` is an example), or `merge.ff`/`merge.verifySignatures` settings. `capture_diagnostics` ignores every git error with `let _ =`, so a failed WIP commit loses the work silently while still recording a `head_commit`.
- **Fix:** add `-c commit.gpgsign=false -c merge.verifySignatures=false -c core.hooksPath=<empty/null device>` (or `--no-verify` on commit/merge) for all Hub-authored commits/merges; treat a failed WIP commit as an error recorded in `diagnostic_json` (`wipCommitError`) rather than ignoring it. Test with a repo that has a failing pre-commit hook and `commit.gpgsign=true`.

### B6 (Medium) `report_usage` can leave a breached budget unenforced

**Resolved** in commit `d7f81c4`; proved by `cost::guard::tests::{failed_enforcement_is_surfaced_audited_and_retried, pending_enforcement_can_be_retried_without_new_usage}`.
`cost/guard.rs::report_usage` calls `hub.apply_event(... BudgetPause ...)` and `ProjectPause` with `let _ =`. The alert row was already committed as "fired" (idempotent), so if the pause fails (e.g. task is `approved`, version race, DB busy) the breach is never retried and the limit is silently not enforced.
- **Fix:** do not swallow errors: collect and surface them (and log + audit `budget.enforcement_failed`); make enforcement retryable (e.g. a `breach_applied_at` column set only after success, re-evaluated at next `report_usage`/claim/sweep). Also pause-project should be one operation with the task blocks (project row update + task blocks audited together or re-driven on recovery).

### B7 (Medium) Lease renewal is not audited; decision log claims otherwise

**Resolved** in commit `1a27215`; proved by `audit::coverage_tests::every_mutating_service_function_writes_an_audit_row` and `state::tests::renewal_is_bounded_and_fenced`.
`lease::renew` publishes `task.lease_renewed` but calls no `audit::append`. `decisions.md` P2-5 says "audited/evented separately", and spec D10/DoD say every mutation has an audit row in the same transaction.
- **Fix:** append an audit row inside the renew transaction. Add a test asserting the row exists. Then grep every other `db().write` in the hub for the same omission (budget/price changes, token issue/revoke, escalation resolve, project pause/resume, settings) and add a generic test: for each public mutating service fn, audit count increases by ≥ 1.

### B8 (Low) `start` does git work before the state guard

**Resolved** in commit `1c42124`; proved by `git::merge::tests::second_start_and_repeated_worktree_create_are_idempotent`.
`state/machine.rs` calls `worktree_create` for `TaskEvent::Start` after only checking the fencing token, *before* the transition table validates `claimed → in_progress`. A second `start` on an `in_progress` task (or on a task in the wrong state) touches git and then fails with `IllegalTransition`. Pre-check the current state (must be `claimed`) before creating the worktree, and make `worktree_create` strictly idempotent. Also compensate: if the DB transaction fails after the worktree was created, log/record it (recovery already reports orphans, but should tie to the task).

### B9 (Low) Misc

**Resolved** in commit `1c42124`; proved by `git::merge::tests::paused_project_defers_merge_until_resume` and `state::tests::recovery_reports_inconsistent_tasks_and_publishes_an_event`.
- `report_usage` pause-project query excludes only `approved`/`blocked`; confirm tasks `approved` but `merge_status=pending` shouldn't also be left to merge during pause (define behavior).
- `lease::recover` reports `inconsistent_tasks` but boot only logs them. Surface them to the UI as an event/dialog and in `db_integrity_check`, since the spec requires "detected and reported".
- Single global `Mutex<Connection>` serializes reads with long writes; keep, but P2-13 perf test must prove `get_available_tasks` < 50 ms at 10k tasks while a merge is in flight (git runs outside the DB lock — verify nothing holds the DB mutex across a git call).
- Untracked `.docs/proton-recovery-phrase.pdf` sits in the repo. It is a credential-recovery document: move it out of the repo and add `*.pdf` / that path to `.gitignore` so it can never be committed. (Not part of the AI's work — flagging for the owner.)
- `.design/Hierachy.svg` shows as modified (owner's design file, untouched by the Phase work — do not include in commits).

## C. What is good (keep as-is)
- Pure transition fn + full-matrix tests + proptest; `apply_event` is the only `tasks.state` writer, enforced by a DB trigger.
- Audit chain, triggers, tamper detection, in-transaction audit for the state machine.
- SQLCipher/keychain fail-closed behavior; CSP and capabilities hardening; single-instance.
- Review rule: reviewer ≠ any attempt author; inspected evidence ids+checksums must match; rejection counter and escalation row in the same transaction.
- Merge from a dedicated integration worktree; user checkout untouched; path-containment checked removal.
- Integer micro-USD cost math; idempotent threshold alerts.

---

# FIX PROMPT (paste to the fixing AI)

```text
You are continuing work on Hierarchy (Tauri 2 + Rust Hub in src-tauri/hub). Phases 1 and 2 were built by another engineer; a review found bugs and unfinished work.

Read first, in this order:
1. .docs/review-phase-1-2.md  (sections A and B are your work list)
2. .docs/build-prompt-phase-1-2.md  (the original spec; it remains the source of truth)
3. .docs/decisions.md and AGENTS.md (Next.js in this repo has breaking changes: read node_modules/next/dist/docs/ before touching frontend code)

Rules: same as the original spec. Commits are factual with NO AI attribution lines (enable .githooks via `git config core.hooksPath .githooks`). Before each commit: cargo fmt, cargo clippy --workspace --all-targets -- -D warnings, cargo test --workspace (set OPENSSL_SRC_PERL via src-tauri/.cargo/config.toml; the portable Perl is in src-tauri/.buildtools), plus `bunx tsc --noEmit` and `bun run lint` for frontend changes. Never edit an already-applied migration; add new numbered migrations. Do not restyle existing UI screens. Do not stage .docs/proton-recovery-phrase.pdf or .design/*.

Work in this order, one commit per item, each with regression tests that FAIL before the fix:
 1. B1 resource locks must live until merge/release/expiry-while-working, and renew must extend them.
 2. B2 expired-but-unswept leases must be treated as stale everywhere (renew/start/post_evidence/release).
 3. B3 pause/hold of a leased task must handle lease + locks (choose a design, log it in decisions.md); no sweeper log spam.
 4. B4 merge failure persistence, merge_retry (command + startup recovery), crash-idempotent merge.
 5. B5 Hub-authored git commits/merges immune to user gpgsign/hooks; WIP commit failures recorded, not ignored.
 6. B6 budget breach enforcement must not be swallowed and must be retryable.
 7. B7 audit rows for lease renewal and a generic "every mutating service fn writes an audit row" test.
 8. B8/B9 low-severity items.
 Then finish the unbuilt work from the original spec, in order:
 9. P2-12: Tauri commands + DTO bindings (ts-rs) + lib/hub client wrappers + dev-console controls for projects, plans (import/lock), tasks (list/detail/transition history/lease countdown/force-release/resume), diff/worktree status, evidence/review/escalation resolve, merge retry, budgets/price table/usage, agent tokens (issue/revoke/list), project pause/resume, stage signoff. Extend .docs/ui-contract.md for EVERY new command and event (screen mapping, UI elements needed, error codes, empty/error states, settings keys).
10. P2-11: rmcp loopback Streamable-HTTP MCP server per spec section 5.9 (bearer token auth, Origin/Host validation, tools incl. report_usage, thin wrappers over the same service functions, audited as actor_type=agent), the full-lifecycle client integration test with the negative cases, and .docs/mcp-dev.md.
11. P2-13: failure-injection tests (kill mid-merge, DB busy, git missing, keychain denied), perf test (10k-task plan import and get_available_tasks < 50 ms, also while a merge runs), and a final pass making decisions.md complete.

Report back using section 10 of the original spec, listing each B-item as fixed/not fixed with the test name that proves it.
```
