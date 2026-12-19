# Blueprint — Hierarchy Multi-Provider AI System

## 1. Purpose & Core Design Principles

Hierarchy governs heterogeneous teams of AI agents — both **built-in Hub-driven agents** (Spec Ingestion, Group Chat orchestration, Browser Subagent, Memory Extraction) and **external MCP clients** (Claude Code, Codex CLI, Gemini CLI, Cursor, local runners). This blueprint defines the **Hub-owned AI Provider System** that lets users plug in any supported frontier, gateway, custom, or local provider under one strict governance, security, and cost-control boundary.

**Binding Architectural Principles:**
1. **Hub-owned runtime & credential broker (Rust in `hierarchy-hub`):** Provider credentials, OAuth refresh flows, HTTP/SSE inference, model discovery, and token accounting live in the Rust Hub — never in browser `localStorage` and never exposed to external MCP agents or untrusted webviews.
2. **Protocol normalization over provider sprawl:** Any number of providers map onto **four canonical wire protocols** (`openai-responses`, `openai-chat`, `anthropic-messages`, `gemini-interactions`), plus per-model protocol overrides for multi-protocol gateways (OpenRouter, OpenCode, LiteLLM, custom proxies).
3. **Zero-plaintext secrets & Windows-safe keychain chunking:** API keys and OAuth tokens are stored exclusively in the OS Keychain via `hierarchy-hub::secrets` (with UTF-16 chunking ≤ 900 code units per entry to avoid Windows Credential Manager's 2,560-byte cap on large JWT/DPoP blobs — proven in Aurer Studio's `ai.rs`). Secrets are never persisted in SQLite, audit logs, error strings, or agent tool outputs.
4. **Cost & tier governance on every hop:** Every built-in inference turn passes through Phase 2's `cost::guard` **before** dispatch and writes an exact `usage_events` row **after** completion (including uncached input, cached read, cache write, output, and thinking tokens).
5. **Cross-provider Reviewer Independence:** The tier router supports pinning **Leader**, **Reviewer**, **Specialist**, **Worker**, and **Auxiliary / Browser** tiers to distinct providers and models — enabling true cross-family verification (e.g., Worker on Gemini Flash / DeepSeek / Ollama, Reviewer on Claude Opus / GPT flagship).

---

## 2. System Layers & Data Flow

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ DESKTOP UI (Settings → Providers & Model · React 19 via lib/hub Tauri IPC) │
│  • Providers Tabs: Accounts · API Keys · Custom Endpoints · Local Models   │
│  • Model Tabs:     Main · Tier Models · Fallbacks · Auxiliary · Delegation │
│  • Secret-free summaries only (ProviderConnectionSummaryDto — never raw!)  │
└───────────────────────────────────┬────────────────────────────────────────┘
                                    │ Tauri IPC (spawn_blocking / async)
┌───────────────────────────────────▼────────────────────────────────────────┐
│ HIERARCHY HUB — PROVIDER SUBSYSTEM (src-tauri/hub/src/providers/)          │
│                                                                            │
│  1. Provider Catalog & Custom Registry (providers/catalog.rs + SQLite)     │
│     • Built-in catalog (12+ providers) + Custom endpoints + Local runtimes │
│     • Dynamic `/models` discovery + capability/context-limit inference     │
│                                                                            │
│  2. Credential Broker & Auth Flows (providers/auth.rs + OS Keychain)       │
│     • OAuth 2.1 PKCE (S256) with ephemeral/preferred loopback listener     │
│     • RFC 9449 ES256 DPoP proofs (e.g. Google AI Ultra per-user quota)     │
│     • Device Code Auth (OpenAI Codex JSON & MiniMax PKCE form dialects)    │
│     • OpenRouter PKCE key exchange                                         │
│     • One-click Local CLI Import (~/.codex, ~/.claude, ~/.gemini)          │
│     • BYOK API keys & zero-auth local loopback endpoints                   │
│     • Automatic pre-expiry token refresh (60s buffer) with single-flight   │
│                                                                            │
│  3. Tier-Aware Router & Fallback Engine (providers/router.rs)              │
│     • Resolves (tier, capabilities, vision?, reasoning?, budget) → target  │
│     • Ordered fallback chain on 429 / 5xx / timeout / provider disabled    │
│     • Cross-provider reviewer isolation & prompt-cache stickiness          │
│                                                                            │
│  4. Unified ModelTransport & SSE Normalizer (providers/transport/)         │
│     • openai_responses.rs  (stateful previous_response_id, prompt_cache_key│
│     • openai_chat.rs       (OpenAI-compat, xAI, DeepSeek, Kimi, GLM, local)│
│     • anthropic.rs         (Messages API, extended thinking, cache_control)│
│     • gemini.rs            (Interactions API, thought signatures, caching) │
│     → Emits canonical `ModelStreamEvent` + `TokenUsage`                    │
│                                                                            │
│  5. Governance Hooks (Cost Guard + Audit Log + Event Bus)                  │
│     • Pre-call `cost::guard::check_budget` (pause on hard cap)             │
│     • Post-call `cost::record_usage` + `price_table` reconciliation        │
│     • Hash-chained `audit_log` on every connect/revoke/route/endpoint edit │
└───────────────────────────────────┬────────────────────────────────────────┘
                                    │ HTTPS (TLS 1.2+) or Loopback Localhost
┌───────────────────────────────────▼────────────────────────────────────────┐
│ UPSTREAM PROVIDERS                                                         │
│  Anthropic · OpenAI · Google Gemini · OpenRouter · OpenCode · xAI          │
│  DeepSeek · Moonshot (Kimi) · Z.ai (GLM) · MiniMax · SubQ                  │
│  Custom Gateways (LiteLLM, vLLM, Azure, Bedrock Proxy) · Local (Ollama/LM) │
└────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Canonical Data Model & Protocols

### 3.1 Supported Wire Protocols (`ProviderProtocol`)

| Protocol ID | Wire Format | Key Capabilities | Primary Users |
| :--- | :--- | :--- | :--- |
| `openai-responses` | `POST /responses` (SSE) | `previous_response_id` stateful chaining, `prompt_cache_key`, reasoning effort, tool calls | OpenAI Platform, ChatGPT/Codex OAuth, OpenCode GPT models |
| `openai-chat` | `POST /chat/completions` (SSE) | Universal compatibility, `reasoning_effort`, streaming tool deltas | OpenRouter, DeepSeek, xAI, Moonshot, Z.ai, SubQ, Ollama, LM Studio, vLLM, custom proxies |
| `anthropic-messages` | `POST /messages` (SSE) | Extended thinking (`thinking_delta` + `thinking_signature`), explicit `cache_control` breakpoints | Anthropic Claude (API + OAuth), MiniMax Anthropic-compatible, OpenCode Claude models |
| `gemini-interactions` | Gemini Interactions / `v1beta` (SSE) | Thought signatures on multi-turn tool calls, `previous_interaction_id`, implicit/explicit caching, DPoP OAuth | Google Gemini (AI Studio API key + Google AI Ultra OAuth) |

> **Per-model protocol override:** Gateways like OpenCode or LiteLLM expose models requiring different wire dialects under one account. Each `ModelDescriptor` may override `protocol` and `api_base_url` discovered from `/models` metadata (validated against HTTPS / loopback rules).

### 3.2 Authentication Matrix (`ProviderAuthKind`)

| Auth Mode | Flow | Storage | Refresh / Rotation |
| :--- | :--- | :--- | :--- |
| **OAuth 2.1 PKCE (`S256`)** | Hub spins up loopback listener (`127.0.0.1:<port><callbackPath>`), opens OS browser, validates `state`, exchanges `code` + `code_verifier`; optional manual paste fallback; optional RFC 9449 ES256 DPoP keypair bound to refresh token. | OS Keychain (`provider:<id>:cred`, chunked ≤ 900 UTF-16 units) | Single-flight refresh mutex 60s before `expires_at` |
| **Device Code Auth** | Hub requests `user_code` + `verification_uri`, UI displays code & link, Hub polls `poll_token_url` with backoff (supports `openai-codex` JSON & `minimax` PKCE form dialects). | OS Keychain (chunked) | Standard refresh token |
| **OpenRouter PKCE** | Browser PKCE exchange that mints a scoped OpenRouter API key straight into Keychain. | OS Keychain | Rotate / revoke in UI |
| **Local CLI Import** | One-click explicit human import from `~/.codex/auth.json`, `~/.claude/.credentials.json`, `~/.gemini/*` (read once on user click, copied into Hierarchy Keychain, never auto-scraped silently). | OS Keychain | Refresh via imported metadata or re-import |
| **API Key (BYOK)** | User pastes key in Settings; Hub validates format + optional `/models` probe, stores in Keychain, returns masked preview (`sk-••••4f2a`). Never returned in plaintext again. | OS Keychain | Replace / revoke |
| **Local / None** | Loopback-only (`127.0.0.1`, `localhost`, `::1`) without mandatory key (optional bearer token). | Metadata in SQLite; optional token in Keychain | N/A |

### 3.3 Built-in Provider Catalog & Custom/Local Extensibility

**Built-in Providers (12+ out of the box, matching Aurer Studio's battle-tested catalog):**
1. **Anthropic** (`anthropic-messages`, OAuth PKCE / CLI import / API key)
2. **OpenAI** (`openai-responses` + `openai-chat` preset, OAuth PKCE / Device Code / Codex CLI import / API key)
3. **Google Gemini** (`gemini-interactions`, API key / OAuth PKCE + ES256 DPoP)
4. **OpenRouter** (`openai-chat`, OpenRouter PKCE / API key, dynamic `/models` with exact `usage.cost`)
5. **OpenCode** (`openai-chat` + per-model protocol overrides, Zen PAYG & Go Subscription presets)
6. **xAI (Grok)** (`openai-chat`, API key)
7. **DeepSeek** (`openai-chat`, API key)
8. **Moonshot AI (Kimi)** (`openai-chat`, Global & CN presets, API key)
9. **Z.ai (GLM)** (`openai-chat`, PAYG & Coding Plan presets, API key)
10. **MiniMax** (`anthropic-messages` & `openai-chat` presets, Device Code OAuth / API key)
11. **SubQ AI** (`openai-chat`, API key)
12. **Ollama / LM Studio / Local OpenAI-Compatible** (`openai-chat`, zero-key loopback presets: Ollama `:11434/v1`, LM Studio `:1234/v1`, llama.cpp `:8080/v1`, vLLM `:8000/v1`)

**Custom Endpoints (`custom_providers` table):**
- User defines `name`, `protocol` (`openai-chat` | `openai-responses` | `anthropic-messages` | `gemini-interactions`), `base_url`, `requires_key`, custom `headers` (non-secret headers in SQLite; secret headers/keys in Keychain), and either auto-discovers models via `GET /models` or adds manual model entries with `context_window`, `max_output_tokens`, `vision`, `reasoning`, and custom pricing rows for `price_table`.
- **URL Security Guard (`validate_provider_url`):** Non-loopback custom endpoints **must** use `https://`. Plain `http://` is permitted **only** for loopback (`localhost`, `127.0.0.1`, `::1`). Embedded credentials (`user:pass@host`) and non-HTTP schemes are rejected.

---

## 4. Tier Routing, Fallback Chains & Delegation

Hierarchy maps **five logical roles** to `(provider_id, model_id, reasoning_effort, endpoint_preset?)`, configurable per **Workspace** (default) with optional **Project** overrides:

| Role / Tier | Default Archetype | Required Capabilities | Typical Provider Pairing |
| :--- | :--- | :--- | :--- |
| **Leader** | Frontier reasoning | Long context, high reasoning, tool use | Anthropic Opus/Sonnet, GPT-6 Astra, Gemini 4 Neon |
| **Reviewer** | Independent verifier | Reasoning + vision (for screenshot evidence) | Distinct provider from Worker (configurable; default Leader tier per D13) |
| **Specialist** | Domain expert | Security audit, Playwright/browser testing, deep debugging | Frontier reasoning or domain-tuned model |
| **Worker** | High-volume coder | Fast tool calling, prompt caching, low cost | Gemini Flash/Hydrogen, Claude Haiku, DeepSeek Flash, Local Qwen3-Coder |
| **Auxiliary** | Internal Hub helpers | Fast vision + compact JSON: **Browser Subagent**, Memory Extraction, Title/Summary | Fast multimodal model (e.g., Gemini Flash / Haiku / GPT-mini) |

### Fallback & Circuit-Breaker Policy
Each tier holds an **ordered fallback list** (`[primary, fallback_1, fallback_2]`).
- **Triggers:** HTTP `429` (rate limit / quota exhausted after retry-after backoff), `5xx` upstream outage, network timeout, or provider temporarily disabled by circuit breaker (3 consecutive failures → 60s half-open cooldown).
- **Non-Fallback Errors (Hard Stop):** Budget ceiling exceeded (`budget.exceeded`), invalid request schema (`400`), or authentication revoked (`401`/`403` → emits `provider.auth_expired` event and pauses rather than silently leaking prompts to an unintended provider unless the user explicitly enabled `allow_cross_provider_fallback`).
- **Privacy Boundary:** Projects marked `local_only = true` (air-gapped / sensitive repos) **strictly reject** any cloud provider in primary or fallback chains — only loopback local providers are eligible.

---

## 5. SQLite Schema Additions (Next Available Migration)

```sql
-- Custom & overridden provider definitions (NO secrets ever stored here)
CREATE TABLE provider_configs (
  id                TEXT PRIMARY KEY,          -- e.g. 'openai', 'anthropic', 'custom_<ulid>'
  workspace_id      TEXT NOT NULL REFERENCES workspaces(id),
  kind              TEXT NOT NULL CHECK (kind IN ('builtin_override', 'custom', 'local')),
  display_name      TEXT NOT NULL,
  protocol          TEXT NOT NULL CHECK (protocol IN ('openai-chat','openai-responses','anthropic-messages','gemini-interactions')),
  base_url          TEXT NOT NULL,
  preset_id         TEXT,
  headers_json      TEXT NOT NULL DEFAULT '{}', -- non-secret headers only
  enabled           INTEGER NOT NULL DEFAULT 1,
  local_only_safe   INTEGER NOT NULL DEFAULT 0,
  last_health_at    INTEGER,
  last_health_ok    INTEGER,
  last_health_msg   TEXT,
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL
);

-- Discovered & manually registered models cache
CREATE TABLE provider_models (
  provider_id             TEXT NOT NULL,
  model_id                TEXT NOT NULL,
  label                   TEXT NOT NULL,
  protocol_override       TEXT,
  api_base_url_override   TEXT,
  context_window          INTEGER NOT NULL,
  max_output_tokens       INTEGER NOT NULL,
  supports_vision         INTEGER NOT NULL DEFAULT 0,
  supports_reasoning      INTEGER NOT NULL DEFAULT 0,
  reasoning_efforts_json  TEXT NOT NULL DEFAULT '[]',
  supports_prompt_cache   INTEGER NOT NULL DEFAULT 0,
  source                  TEXT NOT NULL CHECK (source IN ('builtin','discovered','manual')),
  discovered_at           INTEGER NOT NULL,
  PRIMARY KEY (provider_id, model_id)
);

-- Tier routing & ordered fallback chains (workspace default + optional project override)
CREATE TABLE tier_routes (
  id                      TEXT PRIMARY KEY,
  scope                   TEXT NOT NULL CHECK (scope IN ('workspace','project')),
  scope_ref               TEXT NOT NULL,
  role                    TEXT NOT NULL CHECK (role IN ('leader','reviewer','specialist','worker','browser_subagent','memory_extractor')),
  priority                INTEGER NOT NULL,     -- 0 = primary, 1..N = fallbacks
  provider_id             TEXT NOT NULL,
  model_id                TEXT NOT NULL,
  reasoning_effort        TEXT,
  context_override        INTEGER,
  allow_cross_provider    INTEGER NOT NULL DEFAULT 1,
  updated_at              INTEGER NOT NULL,
  UNIQUE (scope, scope_ref, role, priority)
);
```

---

## 6. Tauri Commands, Events & Audit Surface

### Tauri Commands (all run via `spawn_blocking` / async reqwest, never blocking UI thread)
- `provider_list(workspace_id)` → `Vec<ProviderSummaryDto>` (built-in + custom + local, with secret-free connection summary, health, enabled state, model count)
- `provider_set_api_key(workspace_id, provider_id, api_key, label?)` → validates, writes Keychain, audits `provider.credential_set`, returns masked summary
- `provider_oauth_start(workspace_id, provider_id)` → starts loopback listener (or device code flow), returns `{ session_id, authorize_url, user_code?, verification_uri?, flow_kind }`
- `provider_oauth_complete(session_id, manual_code?)` → completes token exchange, writes Keychain, audits `provider.oauth_connected`
- `provider_oauth_cancel(session_id)` → shuts down loopback listener cleanly
- `provider_cli_detect()` → detects available local CLI auth files (returns hints only, never reads/copies until user clicks)
- `provider_cli_import(workspace_id, provider_id)` → explicit human import into Keychain + audit
- `provider_disconnect(workspace_id, provider_id)` → deletes Keychain entry + chunks, audits `provider.disconnected`
- `provider_custom_upsert(workspace_id, input)` / `provider_custom_delete(workspace_id, id)` → validates URL, saves config, audits
- `provider_test_connection(workspace_id, provider_id)` → probes `/models` (or lightweight ping), updates health columns, returns latency + error code
- `provider_refresh_models(workspace_id, provider_id)` → fetches `/models`, filters non-chat models, caches in `provider_models`, updates `price_table` when gateway returns pricing
- `tier_route_list(scope, scope_ref)` / `tier_route_set(scope, scope_ref, role, chain[])` → updates routing + fallback chains, audits `provider.route_changed`

### Events (`hub://event`)
- `provider.connected`, `provider.disconnected`, `provider.auth_expired`, `provider.health_changed`, `provider.models_refreshed`, `provider.route_changed`, `provider.fallback_triggered`

---

## 7. Security & Hardening Checklist
- [ ] Keychain chunking tested with 4 KB synthetic JWT + DPoP JWK payloads on Windows Credential Manager.
- [ ] `provider_list` / `audit_log` / error messages verified via regex test to never leak API keys, bearer tokens, or refresh tokens.
- [ ] `local_only` project test: attempting to route to any non-loopback provider fails closed with `provider.local_only_blocked`.
- [ ] Single-flight OAuth refresh test: 10 concurrent agent calls on an expiring token trigger exactly **1** refresh request.
- [ ] Non-loopback `http://` custom endpoint rejected with `input.invalid`.
- [ ] All mutating provider commands covered by the existing `audit/coverage_tests.rs`.
