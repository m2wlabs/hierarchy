-- 0010: Phase 3 - evidence validation, vault artifacts, hooks, review policy
-- and leases, escalation ladder columns.
--
-- Invariants enforced here, not only in Rust:
--   * validation_runs, hook_runs and policy_exceptions are append-only;
--   * hooks are never deleted (disable or add a new version);
--   * plan hooks are immutable once the plan is locked.

-- Plan hooks -----------------------------------------------------------------

ALTER TABLE plan_versions ADD COLUMN hooks_json TEXT NOT NULL DEFAULT '[]';

CREATE TRIGGER plan_versions_hooks_immutable
BEFORE UPDATE OF hooks_json ON plan_versions
WHEN OLD.status IN ('locked', 'superseded')
BEGIN
    SELECT RAISE(ABORT, 'plan version is locked: hooks are immutable');
END;

-- Validation runs ------------------------------------------------------------

CREATE TABLE validation_runs (
    id            TEXT PRIMARY KEY,
    task_id       TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    attempt_id    TEXT,
    findings_json TEXT NOT NULL DEFAULT '[]',
    outcome       TEXT NOT NULL CHECK (outcome IN ('passed', 'failed')),
    created_at    INTEGER NOT NULL
);

CREATE INDEX validation_runs_task ON validation_runs (task_id, created_at);

CREATE TRIGGER validation_runs_no_update
BEFORE UPDATE ON validation_runs
BEGIN
    SELECT RAISE(ABORT, 'validation_runs is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER validation_runs_no_delete
BEFORE DELETE ON validation_runs
BEGIN
    SELECT RAISE(ABORT, 'validation_runs is append-only: DELETE is forbidden');
END;

-- Evidence vault artifacts ---------------------------------------------------

CREATE TABLE evidence_artifacts (
    id          TEXT PRIMARY KEY,
    evidence_id TEXT,
    task_id     TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    kind        TEXT NOT NULL,
    sha256      TEXT NOT NULL,
    size_bytes  INTEGER NOT NULL,
    mime        TEXT NOT NULL,
    filename    TEXT,
    created_at  INTEGER NOT NULL
);

CREATE INDEX evidence_artifacts_task ON evidence_artifacts (task_id, created_at);
CREATE INDEX evidence_artifacts_sha ON evidence_artifacts (sha256);

CREATE TRIGGER evidence_artifacts_no_update
BEFORE UPDATE ON evidence_artifacts
BEGIN
    SELECT RAISE(ABORT, 'evidence_artifacts is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER evidence_artifacts_no_delete
BEFORE DELETE ON evidence_artifacts
BEGIN
    SELECT RAISE(ABORT, 'evidence_artifacts is append-only: DELETE is forbidden');
END;

-- Hooks ----------------------------------------------------------------------

CREATE TABLE hooks (
    id          TEXT PRIMARY KEY,
    scope       TEXT NOT NULL CHECK (scope IN ('global', 'plan', 'project', 'stage', 'phase', 'task')),
    scope_ref   TEXT,
    boundary    TEXT NOT NULL CHECK (boundary IN ('before_claim', 'before_complete', 'before_review', 'after_complete')),
    rule_type   TEXT NOT NULL CHECK (rule_type IN ('secret_scan', 'path_guard', 'forbidden_pattern', 'max_diff_size', 'required_file_changed', 'require_evidence_kind', 'import_boundary')),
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

CREATE INDEX hooks_scope ON hooks (scope, scope_ref);

CREATE TRIGGER hooks_no_delete
BEFORE DELETE ON hooks
BEGIN
    SELECT RAISE(ABORT, 'hooks cannot be deleted: disable the hook or add a new version');
END;

CREATE TABLE hook_history (
    id          TEXT PRIMARY KEY,
    hook_id     TEXT NOT NULL,
    version     INTEGER NOT NULL,
    snapshot_json TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

CREATE TABLE hook_runs (
    id            TEXT PRIMARY KEY,
    hook_id       TEXT NOT NULL,
    hook_version  INTEGER NOT NULL,
    task_id       TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    attempt_id    TEXT,
    boundary      TEXT NOT NULL,
    outcome       TEXT NOT NULL CHECK (outcome IN ('pass', 'warn', 'block', 'error', 'waived')),
    findings_json TEXT NOT NULL DEFAULT '[]',
    created_at    INTEGER NOT NULL
);

CREATE INDEX hook_runs_task ON hook_runs (task_id, created_at);

CREATE TRIGGER hook_runs_no_update
BEFORE UPDATE ON hook_runs
BEGIN
    SELECT RAISE(ABORT, 'hook_runs is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER hook_runs_no_delete
BEFORE DELETE ON hook_runs
BEGIN
    SELECT RAISE(ABORT, 'hook_runs is append-only: DELETE is forbidden');
END;

-- Waivers (human only) -------------------------------------------------------

CREATE TABLE policy_exceptions (
    id         TEXT PRIMARY KEY,
    hook_id    TEXT NOT NULL,
    task_id    TEXT,
    scope      TEXT,
    scope_ref  TEXT,
    reason     TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX policy_exceptions_hook ON policy_exceptions (hook_id, task_id);

CREATE TRIGGER policy_exceptions_no_update
BEFORE UPDATE ON policy_exceptions
BEGIN
    SELECT RAISE(ABORT, 'policy_exceptions is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER policy_exceptions_no_delete
BEFORE DELETE ON policy_exceptions
BEGIN
    SELECT RAISE(ABORT, 'policy_exceptions is append-only: DELETE is forbidden');
END;

-- Review policy, requests and leases -----------------------------------------

CREATE TABLE review_policies (
    scope       TEXT NOT NULL CHECK (scope IN ('workspace', 'project', 'stage', 'phase', 'task')),
    scope_ref   TEXT NOT NULL,
    policy_json TEXT NOT NULL,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (scope, scope_ref)
);

CREATE TABLE review_requests (
    id                   TEXT PRIMARY KEY,
    task_id              TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    attempt_id           TEXT,
    policy_snapshot_json TEXT NOT NULL,
    status               TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'claimed', 'done', 'reassigned')),
    claimed_by           TEXT,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL
);

CREATE INDEX review_requests_task ON review_requests (task_id, status);

CREATE TABLE review_leases (
    id                TEXT PRIMARY KEY,
    request_id        TEXT NOT NULL REFERENCES review_requests(id) ON DELETE RESTRICT,
    task_id           TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    reviewer_agent_id TEXT NOT NULL,
    fencing_token     INTEGER NOT NULL,
    acquired_at       INTEGER NOT NULL,
    expires_at        INTEGER NOT NULL,
    released_at       INTEGER,
    release_reason    TEXT
);

CREATE INDEX review_leases_task ON review_leases (task_id, released_at);

ALTER TABLE reviews ADD COLUMN policy_snapshot_json TEXT;
ALTER TABLE reviews ADD COLUMN evidence_ids_json TEXT;
ALTER TABLE reviews ADD COLUMN hook_run_ids_json TEXT;
ALTER TABLE reviews ADD COLUMN actor_type TEXT;

-- Escalation ladder ----------------------------------------------------------

ALTER TABLE escalations ADD COLUMN reason TEXT;
ALTER TABLE escalations ADD COLUMN leader_agent_id TEXT;
ALTER TABLE escalations ADD COLUMN deadline_at INTEGER;

CREATE INDEX escalations_open ON escalations (status, level, deadline_at);

-- Leader guidance, excluded agents, review history ---------------------------

CREATE TABLE task_guidance (
    id            TEXT PRIMARY KEY,
    task_id       TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    escalation_id TEXT,
    guidance      TEXT NOT NULL,
    created_by    TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);

CREATE INDEX task_guidance_task ON task_guidance (task_id, created_at);

ALTER TABLE tasks ADD COLUMN excluded_agent_id TEXT;
