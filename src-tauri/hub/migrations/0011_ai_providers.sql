-- 0011: Phase 4 Track A - multi-provider AI system (blueprint-ai-providers.md §5).
--
-- Secrets never live in these tables: API keys and OAuth tokens are stored in
-- the OS Keychain through the chunked credential broker.

-- Custom & overridden provider definitions (NO secrets ever stored here) -----

CREATE TABLE provider_configs (
    id               TEXT PRIMARY KEY,
    workspace_id     TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    kind             TEXT NOT NULL CHECK (kind IN ('builtin_override', 'custom', 'local')),
    display_name     TEXT NOT NULL,
    protocol         TEXT NOT NULL CHECK (protocol IN ('openai-chat','openai-responses','anthropic-messages','gemini-interactions')),
    base_url         TEXT NOT NULL,
    preset_id        TEXT,
    headers_json     TEXT NOT NULL DEFAULT '{}',
    enabled          INTEGER NOT NULL DEFAULT 1,
    local_only_safe  INTEGER NOT NULL DEFAULT 0,
    last_health_at   INTEGER,
    last_health_ok   INTEGER,
    last_health_msg  TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

CREATE INDEX provider_configs_workspace ON provider_configs (workspace_id);

-- Discovered & manually registered models cache ------------------------------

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

CREATE INDEX provider_models_provider ON provider_models (provider_id);

-- Tier routing & ordered fallback chains (workspace default + optional project override)

CREATE TABLE tier_routes (
    id                      TEXT PRIMARY KEY,
    scope                   TEXT NOT NULL CHECK (scope IN ('workspace','project')),
    scope_ref               TEXT NOT NULL,
    role                    TEXT NOT NULL CHECK (role IN ('leader','reviewer','specialist','worker','browser_subagent','memory_extractor')),
    priority                INTEGER NOT NULL,
    provider_id             TEXT NOT NULL,
    model_id                TEXT NOT NULL,
    reasoning_effort        TEXT,
    context_override        INTEGER,
    allow_cross_provider    INTEGER NOT NULL DEFAULT 1,
    updated_at              INTEGER NOT NULL,
    UNIQUE (scope, scope_ref, role, priority)
);

CREATE INDEX tier_routes_scope ON tier_routes (scope, scope_ref, role, priority);
