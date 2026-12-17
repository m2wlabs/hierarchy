-- 0006: cost guardrails. Money is integer micro-USD, never floats.

CREATE TABLE price_table (
    provider                      TEXT NOT NULL,
    model                         TEXT NOT NULL,
    input_micro_usd_per_mtok      INTEGER NOT NULL CHECK (input_micro_usd_per_mtok >= 0),
    output_micro_usd_per_mtok     INTEGER NOT NULL CHECK (output_micro_usd_per_mtok >= 0),
    cached_input_micro_usd_per_mtok INTEGER CHECK (cached_input_micro_usd_per_mtok >= 0),
    effective_from                INTEGER NOT NULL,
    PRIMARY KEY (provider, model, effective_from)
);

CREATE TABLE usage_events (
    id             TEXT PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    stage_id       TEXT REFERENCES stages(id) ON DELETE RESTRICT,
    task_id        TEXT REFERENCES tasks(id) ON DELETE RESTRICT,
    agent_id       TEXT,
    provider       TEXT NOT NULL,
    model          TEXT NOT NULL,
    input_tokens   INTEGER NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens  INTEGER NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    cached_tokens  INTEGER NOT NULL DEFAULT 0 CHECK (cached_tokens >= 0),
    cost_micro_usd INTEGER NOT NULL CHECK (cost_micro_usd >= 0),
    source         TEXT NOT NULL,
    created_at     INTEGER NOT NULL
);

CREATE INDEX usage_events_task ON usage_events (task_id);
CREATE INDEX usage_events_stage ON usage_events (stage_id);
CREATE INDEX usage_events_project ON usage_events (project_id);

CREATE TRIGGER usage_events_no_update
BEFORE UPDATE ON usage_events
BEGIN
    SELECT RAISE(ABORT, 'usage_events is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER usage_events_no_delete
BEFORE DELETE ON usage_events
BEGIN
    SELECT RAISE(ABORT, 'usage_events is append-only: DELETE is forbidden');
END;

CREATE TABLE budgets (
    id                    TEXT PRIMARY KEY,
    scope                 TEXT NOT NULL CHECK (scope IN ('task', 'stage', 'project')),
    scope_id              TEXT NOT NULL,
    token_limit           INTEGER CHECK (token_limit IS NULL OR token_limit >= 0),
    cost_limit_micro_usd  INTEGER CHECK (cost_limit_micro_usd IS NULL OR cost_limit_micro_usd >= 0),
    warn_threshold_pct    INTEGER NOT NULL DEFAULT 80 CHECK (warn_threshold_pct BETWEEN 1 AND 100),
    over_limit_action     TEXT NOT NULL CHECK (over_limit_action IN ('pause_task', 'pause_project', 'notify')),
    UNIQUE (scope, scope_id)
);

-- Makes warnings idempotent: one row per (budget, threshold).
CREATE TABLE budget_alerts (
    budget_id     TEXT NOT NULL REFERENCES budgets(id) ON DELETE RESTRICT,
    threshold_pct INTEGER NOT NULL,
    fired_at      INTEGER NOT NULL,
    PRIMARY KEY (budget_id, threshold_pct)
);

-- Seeded price table: ESTIMATES, editable from the UI (price_table_set).
-- Values are micro-USD per million tokens.
INSERT INTO price_table
    (provider, model, input_micro_usd_per_mtok, output_micro_usd_per_mtok,
     cached_input_micro_usd_per_mtok, effective_from)
VALUES
    ('anthropic', 'claude-opus-4',     15000000, 75000000, 1500000, 0),
    ('anthropic', 'claude-sonnet-4',    3000000, 15000000,  300000, 0),
    ('anthropic', 'claude-haiku-4',     1000000,  5000000,  100000, 0),
    ('openai',    'gpt-4o',             2500000, 10000000, 1250000, 0),
    ('openai',    'gpt-4o-mini',         150000,   600000,   75000, 0),
    ('openai',    'o4-mini',            1100000,  4400000,  275000, 0),
    ('google',    'gemini-2.5-flash',    300000,  2500000,   75000, 0),
    ('google',    'gemini-2.5-pro',     1250000, 10000000,  312500, 0);
