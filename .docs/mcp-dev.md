# MCP Developer Guide

Hierarchy runs a loopback [Model Context Protocol](https://modelcontextprotocol.io/)
server (rmcp 3.15, Streamable HTTP) inside the desktop app. Agents call the same
governed Hub services as the UI; every mutation is audited with
`actor_type = 'agent'`.

## Endpoint and lifecycle

- **Endpoint:** `http://127.0.0.1:<port>/mcp`. The server binds loopback only
  (`127.0.0.1`), never `0.0.0.0`.
- **Port:** read from the computer setting `hub.port`. If unset (or `0`), an
  ephemeral port is chosen and persisted back to `hub.port`. Change the setting
  and restart the server if you need a fixed port.
- **Auto-start:** the app starts the server during boot. A start failure is
  logged and shown in MCP status; the rest of the app still works.
- **Manual control:** Tauri commands `mcp_status`, `mcp_start`, `mcp_stop`
  (wrappers `hub.mcpStatus()`, `hub.mcpStart()`, `hub.mcpStop()`); the dev
  console has an **MCP server** section with Start/Stop and the live URL.
- **Events:** `mcp.status` on the Hub event channel (`{ running, port, error? }`).

## Authentication

Every HTTP request to `/mcp` must send:

```
Authorization: Bearer <agent token>
```

- Tokens are issued and revoked **only by a human** in the app
  (**Settings > Agents**, or Tauri commands `agent_token_issue` /
  `agent_token_revoke`; dev console has both). Plaintext is shown once.
- Missing, malformed, unknown or revoked tokens get `401 Unauthorized` with
  `WWW-Authenticate: Bearer` before any MCP session/tool runs and before any
  tool audit row is written.
- **Host / Origin checks:** requests with a non-loopback `Host` or a foreign
  `Origin` get `403 Forbidden`. Allowed hosts are `127.0.0.1`, `localhost`,
  `[::1]` with any port; allowed origins are `http://127.0.0.1:<port>` and
  `http://localhost:<port>`.
- **Rate limit:** a light per-minute limit (240 requests/minute) returns
  `429 Too Many Requests` with `Retry-After`.
- All HTTP-level rejections use a JSON body `{ "error": { "code", "message",
  "retryable" } }` with codes `auth.invalid_token` (401),
  `auth.forbidden_origin` (403) and `rate.limited` (429).

## Connecting a client

MCP Inspector (CLI):

```bash
npx @modelcontextprotocol/inspector \
  --transport http \
  --server-url http://127.0.0.1:<port>/mcp \
  --header "Authorization: Bearer <agent token>"
```

Generic client config (header-based auth):

```json
{
  "mcpServers": {
    "hierarchy": {
      "type": "http",
      "url": "http://127.0.0.1:<port>/mcp",
      "headers": {
        "Authorization": "Bearer <agent token>"
      }
    }
  }
}
```

The server uses Streamable HTTP with JSON responses and stateless-style
requests (legacy session mode off), so a plain HTTP client that sends
`initialize` then `tools/list` / `tools/call` with the `Authorization` header
works too.

## Tools

Tool results are text content containing JSON. A tool failure sets
`isError: true` and returns `{ "error": { "code", "message", "retryable" } }`
using the same stable codes as the Tauri layer (see `ui-contract.md`). Every
tool call also writes an audit row `mcp.tool_called` with actor = the agent and
payload `{ "tool", "ok" }`; mutating services add their own audit rows.

| Tool | Arguments | Result / notes |
| :-- | :-- | :-- |
| `register_agent` | none | Returns the authenticated agent record. **Deviation:** the spec's MCP `register_agent` cannot issue tokens over an unauthenticated channel; tokens are human-issued only. Calling this tool authenticates and returns the caller. |
| `get_project_state` | `project_id` | Project, active plan summary, stages/phases with status, task counts. |
| `get_available_tasks` | `plan_id` or `project_id` | Compact list `{ id, title, state, version }` of tasks this agent may claim now (dependencies approved + merged, active project, uncontended locks, tier and declared capabilities). Call `get_task_context` for full details. |
| `get_task_context` | `task_id` | Task definition, dependency states, latest attempt diagnostics, evidence, rejection feedback, worktree path, lessons (empty in Phase 2). |
| `claim_task` | `task_id`, optional `expected_version` | **Claims and starts** the task in one call (the tool list has no `start_task`): grants a lease + fencing token and creates the worktree. If `start` fails, the claim is released with reason `start_failed`. Returns `{ task, lease }`. |
| `renew_task_lock` | `task_id`, `fencing_token` | Extends the lease and its resource/path locks. Bounded by `agents.lease_max_renewals`; audited. |
| `release_task` | `task_id`, optional `fencing_token`, optional `reason` | Releases the lease, locks and attempt; task returns to `pending`. |
| `post_evidence` | `task_id`, `fencing_token`, `kind`, `payload` | Inserts append-only evidence and runs structural validation. Missing kinds return `evidence.invalid`; the task stays `in_progress` so the agent can add evidence. When all required kinds are present the task moves to `in_review`, the lease ends and locks are held indefinitely until merge. |
| `request_review` | `task_id`, optional `fencing_token` | Idempotent if the task is already `in_review`. If still `evidence_posted`, checks the caller (and fencing token when given) and runs the same validation/transition as `post_evidence`. |
| `get_review_queue` | optional `plan_id` | Tasks in review with latest evidence ids and checksums. |
| `post_review` | `task_id`, `approved`, optional `feedback`, `inspected_evidence: [{ id, checksum_sha256 }]` | Reviewer-only. Self-review returns `review.self_review`; stale or partial evidence lists return `review.stale_evidence`. Approval triggers the merge gate. |
| `report_usage` | `project_id`, optional `task_id` / `stage_id`, `provider`, `model`, `input_tokens`, `output_tokens`, `cached_tokens`, `cost_micro_usd`, `source` | **Phase 2 addition:** feeds the cost guard and returns warnings, breaches and `enforcement_errors`. |

Phase 3 additions (`check_hooks`, `report_hook_violation`, `claim_review`,
`release_review`, `get_escalations`, `resolve_escalation`):
- `post_evidence` takes an optional `artifact` (`{ filename?, mime, data_base64 }`)
  that is stored in the encrypted vault; inline `payload` stays limited to
  64 KiB. Validation runs immediately; `evidence.invalid` includes a `findings`
  array (`code`, `kind`, `evidence_id`, `message`, `severity`). A failed
  validation rejects the attempt; the next `post_evidence` starts a fresh
  attempt. Claims in assertion/manual-note payloads are cross-checked against
  the claim lexicon and the Hub-recomputed worktree diff.
- `check_hooks` takes `task_id`: dry-runs the effective hooks at every boundary
  (no state change, no `hook_runs`). Returns `{ task_id, blocked, boundaries:
  [{ boundary, blocked, findings }] }`.
- `report_hook_violation` takes `task_id`, optional `hook_id`, `details`
  (required, non-empty), optional `severity` (`warning` default, `critical`
  opens a `critical_hook_violation` escalation). Audited; returns
  `{ recorded, task_id, escalation_id? }`.
- `claim_review` takes `task_id`: reviewer must satisfy the policy snapshot,
  tier and capabilities, must not be the author of any attempt, and must not
  already hold a review lease (`review.lease_held`). Returns `{ lease_id,
  request_id, task_id, reviewer_agent_id, fencing_token, expires_at }`.
- `release_review` takes `task_id`, optional `fencing_token`: releases the
  caller's lease (`review.lease_not_held` if not held).
- `get_review_queue` takes optional `plan_id`: returns only tasks the caller
  is eligible to review, with latest evidence ids/checksums and lease holder.
- `post_review` takes `task_id`, `approved`, optional `feedback`,
  `inspected_evidence: [{ id, checksum_sha256 }]`. Reviewer must be eligible
  and inspect the exact latest evidence set. Approval runs `before_review`
  hooks and the merge gate (hooks + optional `project.verify_command`); a
  failing check returns `merge_check_failed` with the task back in
  `in_progress`.
- `get_escalations` takes optional `include_resolved` (default `false`):
  returns `{ escalations: [...] }` visible to the caller (assigned leaders see
  their leader escalations plus human-level ones) with `{ id, task_id, level,
  status, reason, leader_agent_id, deadline_at, created_at, resolved_at,
  resolution }`.
- `resolve_escalation` takes `escalation_id`, `action`, optional `guidance`.
  The assigned leader may use `send_back_with_guidance`, `reassign`
  (excluding the failing agent) or `request_human`; workers get
  `state.forbidden`. Leaders never approve or waive. Returns `{ task }`.
- `get_task_context` adds `validation_findings` (latest run `{ outcome,
  findings, created_at }` or `null`), `guidance` (leader guidance rows),
  `rejection_feedback`, and `escalations` (open escalations for the task).
- `get_review_queue` requires the caller to be a reviewer-tier agent; under
  the default policy (`min_tier = leader`) worker tokens see an empty queue.

Phase 4 Track B additions (conversations, shared memory):
- `send_message` takes `conversation_id`, `body`, optional `target_agent_id`.
  Messages are redacted before storage. Every message is mirrored into the
  human-visible transcript; an agent's private context receives only messages
  targeted at it, its own messages, and untargeted human messages. Returns
  `{ message }`.
- `get_messages` takes `conversation_id`, optional `limit`: returns the full
  human-visible transcript `{ messages: [...] }`.
- `request_agent_action` takes `conversation_id`, `target_agent_id`, `body`:
  sends a targeted message with `workflow.action_request = true`. Returns
  `{ message }`.
- `query_memory` takes `query`, optional `workspace_id`, `project_id`, `scope`
  (`project`|`workspace`|`global`), `kind`, `limit`: BM25 + upvotes + reuse +
  scope-priority ranking. Each call increments `reuse_count` and audits
  `memory.reused`. Returns `{ entries }`.
- `post_memory` takes `scope`, `kind`, `title`, `body`, optional
  `workspace_id`, `project_id`, `task_id`, `tags`. Secrets and PII (emails,
  phone numbers, SSNs) are redacted before storage. Returns `{ entry }`.
- `upvote_memory` takes `memory_id`: increments upvotes and audits
  `memory.upvoted`. Returns `{ entry }`.
- Successful task approval (`post_review` approved) automatically extracts a
  project-scoped lesson from the task when workspace setting
  `memory.auto_extract` is true (default); one lesson per task.

Evidence `kind` values follow the plan (`command_result`, `test_output`,
`diff_summary`, `screenshot`, `log_excerpt`, `manual_note`, `file_diff`,
`assertion`).

## Error mapping

HTTP-level errors are returned before MCP handling: `401` (`auth.invalid_token`),
`403` (`auth.forbidden_origin`, bad Host/Origin), `429` (`rate.limited`).
Within a session every domain error is a tool result with `isError: true` and a
Hub error code (for example `lease.stale`, `lock.contended`,
`review.self_review`, `review.stale_evidence`, `task.dependencies_not_ready`,
`budget.exhausted`, `project.paused`).

## Verification

The end-to-end test suite `src-tauri/hub/tests/mcp.rs` drives a real rmcp
Streamable HTTP client against the server and covers:

- full lifecycle: `register_agent` → `get_project_state` → `get_available_tasks`
  → `claim_task` (worktree + real commit) → `renew_task_lock` → `post_evidence`
  → `request_review` → reviewer `get_review_queue` → `post_review` approved →
  merge on the integration branch, base branch/checkout untouched, dependent
  task unlocked; audit chain verified;
- negatives: self-review (`review.self_review`), zombie lease after expiry
  (`lease.stale` for evidence/renew/release), missing/malformed/unknown/revoked
  tokens (401, no tool audit rows), foreign `Origin` (403), contended lock
  (`lock.contended`, hidden from `get_available_tasks`), unready dependency
  (`task.dependencies_not_ready`);
- Phase 3 flow: fake `file_diff` rejected with `evidence.diff_mismatch`,
  secret hook blocked with `hook.blocked`, `check_hooks` blocked report,
  `report_hook_violation`, real evidence moves to `in_review`, human
  `review_reassign` to reviewer-2 makes reviewer-1 ineligible
  (`review.not_eligible`), reviewer-2 claims/reviews, merge unlocks the
  dependent task, and `get_escalations` returns the expected shape.

Run it with:

```bash
cd src-tauri && cargo test -p hierarchy-hub --test mcp
```


## Canvas MCP tools (Phase 4 Track C)

Nine tools are registered in `hub/src/mcp/tools.rs` and shared by Tauri commands and the MCP server:

| Tool | Purpose |
| --- | --- |
| `canvas_get_graph` | Load blueprint or live scene (nodes, edges, drift, unmapped count, lock state). Optional filters: `graph_kind`, `zoom_level`, `parent_id`, `only_unmapped`. |
| `canvas_get_unmapped` | List live file nodes with `mapped_state == "unmapped"` (phase-gate work tray). |
| `canvas_search_icons` | Search curated offline/cached icons; returns metadata for icon selection. |
| `canvas_upsert_nodes` | Upsert draft blueprint or live nodes (labels, lanes, zoom levels, paths/globs, contracts, icons, states). |
| `canvas_upsert_edges` | Upsert typed 90-degree edges with ports/direction/waypoints. |
| `canvas_sync_live_map` | Sync merged `changed_files` into live map file nodes and tasks/agent badges. |
| `canvas_trace_path` | Trace downstream/upstream/both hops from a node and return diagnostics (cycles, dead ends, orphans, unguarded entrypoints, hotspots). |
| `canvas_check_drift` | Run the architecture drift engine and return violations/outcome. |
| `canvas_propose_change_order` | Leader (or human) proposes a formal Change Order against the locked plan; human approval applies it and writes a snapshot. |

Role matrix:

- **Workers:** read-only for both graphs (`canvas_get_graph`, `canvas_get_unmapped`, `canvas_trace_path`, `canvas_check_drift`, icon search). Writes return `Forbidden`.
- **Leaders:** own Live Codebase Map (`graph_kind: "live"` writes, sync, drift checks); can propose Change Orders for a locked blueprint but cannot apply them.
- **Human:** owns the Architecture Plan; edits draft blueprint, applies/rejects Change Orders, unpins nodes, uploads SVG icons. Locked blueprint structural writes return `canvas.plan_locked` until amended by Change Order.
- **Chosen AI in draft co-design:** edits draft blueprint only while unlocked; every write is audited. Live sync after merge upserts file nodes and rechecks drift.

Leader workflow: after `task.merged` files appear, call `canvas_get_unmapped`, organize and connect nodes with `canvas_upsert_nodes` / `canvas_upsert_edges`, call `canvas_check_drift` until clean, then advance the phase. The UI refreshes automatically on `graph.delta` and related graph events. Backend integration test: `phase4_canvas_mcp_tools_enforce_roles_and_file_verification` in `src-tauri/hub/tests/mcp.rs`.

## In-App Browser MCP tools (Phase 4 Track D)

Twelve tools are registered in `hub/src/mcp/browser_tools.rs` and share the unified `hierarchy_hub::browser` governance engine with Tauri UI commands:

| Tool | Engine | Purpose |
| --- | --- | --- |
| `browser_web_search` | Research (`ai-research` / HTTP) | Zero-key multi-engine search (`DuckDuckGo -> Bing -> Brave`) with redirect unwrapping and challenge detection. |
| `browser_read_page` | Research (`dom_smoothie`) | Public-URL readability extraction with SSRF/private-IP/DNS guard and char budgeting (`200..=24000`, default `8000`). |
| `browser_image_search` | Research + Public API | Link-only stock image search (`Unsplash`, `Pexels`, `Pixabay`, `Openverse`, `Wikimedia`). |
| `browser_open_session` | CDP | Open an isolated Chromium/Edge session (`BrowserContext` + ephemeral `--user-data-dir`, max 4 concurrent per workspace). |
| `browser_navigate` | CDP | Navigate after `Deny > Ask > Allow` policy gate, Hub MCP port / metadata / Auth / Payment hard blocks, CAPTCHA detection, and cross-origin `uploads/` wipe. |
| `browser_snapshot` | CDP | Compact Accessibility Tree with `@eN` refs, password/CC/cross-origin-iframe redaction, and optional Rust Set-of-Mark PNG. |
| `browser_act` | CDP | Execute one trusted native CDP action (`click`, `fill`, `type`, `press_key`, `select_option`, `scroll`, `hover`, `wait_for`, `set_input_files`) with `event.isTrusted === true`. |
| `browser_batch` | CDP | Execute up to 25 actions in one turn with per-step origin, CAPTCHA, and takeover guard checks. |
| `browser_screenshot` | CDP | Capture PNG, mask sensitive rects solid black in Rust, encrypt directly into Phase 3 Evidence Vault (AES-256-GCM), write `browser_host_facts`, and optionally attach as `hub_browser_verified` task evidence. |
| `browser_diagnostics` | CDP | Redacted console logs, uncaught exceptions, and network status table (strips `Cookie`, `Authorization`, `X-Api-Key`, sensitive query params, and secrets). |
| `browser_upload_stage` | Sandbox | Stage a single-segment upload file into `<AppData>/browser_sandbox/sessions/<id>/uploads/`. |
| `browser_close_session` | CDP | Close session, wipe `uploads/` and ephemeral profile, and finalize append-only `browser_host_facts`. |

Integration test: `src-tauri/hub/tests/browser_mcp.rs` (`cargo test -p hierarchy-hub --test browser_mcp`).
