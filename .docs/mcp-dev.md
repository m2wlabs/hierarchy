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

Evidence `kind` values follow the plan (Phase 2: `command_result`,
`test_output`, `diff_summary`, `screenshot`, `log_excerpt`, `manual_note`).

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
  (`task.dependencies_not_ready`).

Run it with:

```bash
cd src-tauri && cargo test -p hierarchy-hub --test mcp
```
