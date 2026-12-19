-- 0014: Phase 4 Track D — In-App Browser & Agentic Browser-Use System.
--
-- Adds:
--   * projects.dev_ports_json: explicit loopback dev ports allowed for project browser testing.
--   * browser_actuation_rules: scoped Deny > Ask > Allow origin policies.
--   * browser_sessions: managed native webview & CDP automation sessions.
--   * browser_host_facts: append-only tamper-evident host provenance (protected by triggers).
--   * hooks.rule_type CHECK extended with 'require_clean_browser_check'.

ALTER TABLE projects ADD COLUMN dev_ports_json TEXT NOT NULL DEFAULT '[]';

CREATE TABLE browser_actuation_rules (
    id          TEXT PRIMARY KEY,
    scope       TEXT NOT NULL CHECK (scope IN ('global', 'workspace', 'project')),
    scope_ref   TEXT NOT NULL,
    action_kind TEXT NOT NULL CHECK (action_kind IN ('read_url', 'execute_url', 'download_url')),
    origin_glob TEXT NOT NULL,
    effect      TEXT NOT NULL CHECK (effect IN ('allow', 'ask', 'deny')),
    created_by  TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    UNIQUE (scope, scope_ref, action_kind, origin_glob)
);

CREATE INDEX idx_browser_rules_scope ON browser_actuation_rules (scope, scope_ref, action_kind);

CREATE TABLE browser_sessions (
    id              TEXT PRIMARY KEY,
    workspace_id    TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    project_id      TEXT REFERENCES projects(id) ON DELETE SET NULL,
    task_id         TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    attempt_id      TEXT,
    agent_id        TEXT,
    engine          TEXT NOT NULL CHECK (engine IN ('native_webview', 'cdp_chromium', 'cdp_attached')),
    status          TEXT NOT NULL CHECK (status IN ('running', 'idle', 'waiting_permission', 'waiting_human', 'human_takeover', 'closed')),
    current_url     TEXT,
    viewport_width  INTEGER NOT NULL DEFAULT 1280,
    viewport_height INTEGER NOT NULL DEFAULT 800,
    created_at      INTEGER NOT NULL,
    last_active_at  INTEGER NOT NULL,
    closed_at       INTEGER
);

CREATE INDEX idx_browser_sessions_workspace ON browser_sessions (workspace_id, status, last_active_at DESC);
CREATE INDEX idx_browser_sessions_task ON browser_sessions (task_id, created_at DESC);

-- Append-only tamper-evident host provenance.
CREATE TABLE browser_host_facts (
    id                   TEXT PRIMARY KEY,
    session_id           TEXT NOT NULL REFERENCES browser_sessions(id) ON DELETE RESTRICT,
    task_id              TEXT REFERENCES tasks(id) ON DELETE RESTRICT,
    attempt_id           TEXT,
    step_index           INTEGER NOT NULL,
    event_kind           TEXT NOT NULL CHECK (event_kind IN ('navigation', 'action', 'screenshot', 'blocked', 'permission_declined', 'download', 'session_closed')),
    origin               TEXT,
    url_redacted         TEXT,
    status_code          INTEGER,
    block_reason         TEXT,
    vault_artifact_id    TEXT,
    vault_sha256         TEXT,
    console_error_delta  INTEGER NOT NULL DEFAULT 0,
    failed_request_delta INTEGER NOT NULL DEFAULT 0,
    details_json         TEXT NOT NULL DEFAULT '{}',
    created_at           INTEGER NOT NULL
);

CREATE INDEX idx_browser_host_facts_session ON browser_host_facts (session_id, step_index, created_at);
CREATE INDEX idx_browser_host_facts_task ON browser_host_facts (task_id, created_at);
CREATE INDEX idx_browser_host_facts_sha ON browser_host_facts (vault_sha256);

CREATE TRIGGER browser_host_facts_no_update
BEFORE UPDATE ON browser_host_facts
BEGIN
    SELECT RAISE(ABORT, 'browser_host_facts is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER browser_host_facts_no_delete
BEFORE DELETE ON browser_host_facts
BEGIN
    SELECT RAISE(ABORT, 'browser_host_facts is append-only: DELETE is forbidden');
END;

-- Extend hooks.rule_type CHECK to allow 'require_clean_browser_check'.
DROP TRIGGER IF EXISTS hooks_no_delete;

CREATE TABLE hooks_new (
    id          TEXT PRIMARY KEY,
    scope       TEXT NOT NULL CHECK (scope IN ('global', 'plan', 'project', 'stage', 'phase', 'task')),
    scope_ref   TEXT,
    boundary    TEXT NOT NULL CHECK (boundary IN ('before_claim', 'before_complete', 'before_review', 'after_complete')),
    rule_type   TEXT NOT NULL CHECK (rule_type IN ('secret_scan', 'path_guard', 'forbidden_pattern', 'max_diff_size', 'required_file_changed', 'require_evidence_kind', 'import_boundary', 'require_clean_browser_check')),
    params_json TEXT NOT NULL,
    action      TEXT NOT NULL CHECK (action IN ('block', 'warn', 'notify', 'require_evidence')),
    severity    TEXT NOT NULL DEFAULT 'warning' CHECK (severity IN ('info', 'warning', 'critical')),
    source      TEXT NOT NULL CHECK (source IN ('plan', 'human')),
    enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    version     INTEGER NOT NULL DEFAULT 1,
    created_by  TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

INSERT INTO hooks_new SELECT * FROM hooks;
DROP TABLE hooks;
ALTER TABLE hooks_new RENAME TO hooks;

CREATE INDEX hooks_scope ON hooks (scope, scope_ref);

CREATE TRIGGER hooks_no_delete
BEFORE DELETE ON hooks
BEGIN
    SELECT RAISE(ABORT, 'hooks cannot be deleted: disable the hook or add a new version');
END;
