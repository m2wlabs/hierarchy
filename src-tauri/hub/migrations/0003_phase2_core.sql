-- 0003: Phase 2 core - plan model, tasks, state machine support, leases,
-- attempts, evidence, reviews, escalations, agents, resource locks.
--
-- Invariants enforced here, not only in Rust:
--   * a locked plan's definitional rows are immutable;
--   * tasks.state can only change together with a task_transitions row;
--   * evidence and reviews are append-only.

-- Plan model ----------------------------------------------------------------

CREATE TABLE plan_versions (
    id             TEXT PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    version        INTEGER NOT NULL,
    spec_hash      TEXT NOT NULL,
    blueprint_hash TEXT,
    status         TEXT NOT NULL DEFAULT 'draft'
                       CHECK (status IN ('draft', 'locked', 'superseded')),
    locked_at      INTEGER,
    locked_by      TEXT,
    created_at     INTEGER NOT NULL,
    UNIQUE (project_id, version)
);

CREATE INDEX plan_versions_project ON plan_versions (project_id, status);

CREATE TABLE stages (
    id                 TEXT PRIMARY KEY,
    plan_version_id    TEXT NOT NULL REFERENCES plan_versions(id) ON DELETE RESTRICT,
    ordinal            INTEGER NOT NULL,
    name               TEXT NOT NULL,
    description        TEXT,
    entry_criteria_json TEXT NOT NULL DEFAULT '[]',
    exit_criteria_json  TEXT NOT NULL DEFAULT '[]',
    status             TEXT NOT NULL DEFAULT 'locked'
                           CHECK (status IN ('locked', 'active', 'complete')),
    UNIQUE (plan_version_id, ordinal)
);

CREATE TABLE phases (
    id          TEXT PRIMARY KEY,
    stage_id    TEXT NOT NULL REFERENCES stages(id) ON DELETE RESTRICT,
    ordinal     INTEGER NOT NULL,
    name        TEXT NOT NULL,
    description TEXT,
    status      TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'active', 'complete')),
    UNIQUE (stage_id, ordinal)
);

CREATE TABLE agents (
    id                        TEXT PRIMARY KEY,
    name                      TEXT NOT NULL UNIQUE,
    provider                  TEXT NOT NULL,
    model                     TEXT NOT NULL,
    tier                      TEXT NOT NULL CHECK (tier IN ('worker', 'specialist', 'reviewer', 'leader')),
    declared_capabilities_json TEXT NOT NULL DEFAULT '[]',
    trust_state               TEXT NOT NULL DEFAULT 'unverified'
                                  CHECK (trust_state IN ('unverified', 'verified', 'restricted', 'revoked')),
    token_hash                TEXT UNIQUE,
    status                    TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'revoked')),
    last_seen_at              INTEGER,
    created_at                INTEGER NOT NULL
);

CREATE TABLE tasks (
    id                        TEXT PRIMARY KEY,
    phase_id                  TEXT NOT NULL REFERENCES phases(id) ON DELETE RESTRICT,
    ordinal                   INTEGER NOT NULL,
    title                     TEXT NOT NULL,
    description               TEXT,
    state                     TEXT NOT NULL DEFAULT 'pending'
                                  CHECK (state IN ('pending', 'claimed', 'in_progress', 'evidence_posted', 'in_review', 'approved', 'blocked')),
    version                   INTEGER NOT NULL DEFAULT 0,
    assigned_agent_id         TEXT REFERENCES agents(id) ON DELETE RESTRICT,
    rejection_count           INTEGER NOT NULL DEFAULT 0,
    block_reason              TEXT,
    resume_to                 TEXT,
    merge_status              TEXT NOT NULL DEFAULT 'not_ready'
                                  CHECK (merge_status IN ('not_ready', 'pending', 'merged', 'conflict', 'failed')),
    branch_name               TEXT,
    worktree_path             TEXT,
    base_commit               TEXT,
    head_commit               TEXT,
    merge_commit              TEXT,
    min_tier                  TEXT NOT NULL CHECK (min_tier IN ('worker', 'specialist', 'reviewer', 'leader')),
    required_capabilities_json TEXT NOT NULL DEFAULT '[]',
    required_evidence_json     TEXT NOT NULL DEFAULT '[]',
    lock_keys_json             TEXT NOT NULL DEFAULT '[]',
    touches_paths_json         TEXT NOT NULL DEFAULT '[]',
    created_at                INTEGER NOT NULL,
    updated_at                INTEGER NOT NULL,
    UNIQUE (phase_id, ordinal)
);

CREATE INDEX tasks_state ON tasks (state);
CREATE INDEX tasks_phase ON tasks (phase_id);
CREATE INDEX tasks_agent ON tasks (assigned_agent_id);

CREATE TABLE task_dependencies (
    task_id            TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    depends_on_task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    PRIMARY KEY (task_id, depends_on_task_id),
    CHECK (task_id <> depends_on_task_id)
);

CREATE INDEX task_dependencies_dep ON task_dependencies (depends_on_task_id);

-- State machine support -----------------------------------------------------

CREATE TABLE task_transitions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id     TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    from_state  TEXT NOT NULL,
    to_state    TEXT NOT NULL,
    event       TEXT NOT NULL,
    actor_type  TEXT NOT NULL CHECK (actor_type IN ('human', 'agent', 'system', 'policy')),
    actor_id    TEXT,
    reason      TEXT,
    ts          INTEGER NOT NULL
);

CREATE INDEX task_transitions_task ON task_transitions (task_id, id);

CREATE TABLE task_attempts (
    id              TEXT PRIMARY KEY,
    task_id         TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    attempt_no      INTEGER NOT NULL,
    agent_id        TEXT,
    started_at      INTEGER NOT NULL,
    ended_at        INTEGER,
    end_reason      TEXT,
    base_commit     TEXT,
    head_commit     TEXT,
    diagnostic_json TEXT NOT NULL DEFAULT '{}',
    UNIQUE (task_id, attempt_no)
);

CREATE TABLE leases (
    id             TEXT PRIMARY KEY,
    task_id        TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    agent_id       TEXT NOT NULL,
    fencing_token  INTEGER NOT NULL,
    acquired_at    INTEGER NOT NULL,
    expires_at     INTEGER NOT NULL,
    renewals       INTEGER NOT NULL DEFAULT 0,
    released_at    INTEGER,
    release_reason TEXT
);

CREATE INDEX leases_task ON leases (task_id, released_at);
CREATE INDEX leases_expiry ON leases (expires_at);

-- Evidence & review ---------------------------------------------------------

CREATE TABLE evidence (
    id              TEXT PRIMARY KEY,
    task_id         TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    attempt_id      TEXT REFERENCES task_attempts(id) ON DELETE RESTRICT,
    agent_id        TEXT,
    kind            TEXT NOT NULL CHECK (kind IN ('test_output', 'file_diff', 'screenshot', 'command_result', 'log_output', 'assertion')),
    payload_json    TEXT NOT NULL,
    checksum_sha256 TEXT NOT NULL,
    created_at      INTEGER NOT NULL
);

CREATE INDEX evidence_task ON evidence (task_id, created_at);

CREATE TABLE reviews (
    id                 TEXT PRIMARY KEY,
    task_id            TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    reviewer_agent_id  TEXT,
    decision           TEXT NOT NULL CHECK (decision IN ('approved', 'rejected')),
    feedback           TEXT,
    inspected_json     TEXT NOT NULL DEFAULT '[]',
    created_at         INTEGER NOT NULL
);

CREATE INDEX reviews_task ON reviews (task_id, created_at);

CREATE TABLE escalations (
    id          TEXT PRIMARY KEY,
    task_id     TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    level       TEXT NOT NULL CHECK (level IN ('leader', 'human')),
    status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'resolved', 'cancelled')),
    created_at  INTEGER NOT NULL,
    resolved_at INTEGER,
    resolution  TEXT
);

CREATE INDEX escalations_task ON escalations (task_id, status);

CREATE TABLE resource_locks (
    lock_key    TEXT NOT NULL,
    task_id     TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    acquired_at INTEGER NOT NULL,
    expires_at  INTEGER,
    PRIMARY KEY (lock_key, task_id)
);

CREATE INDEX resource_locks_task ON resource_locks (task_id);

-- Plan immutability after lock ----------------------------------------------

CREATE TRIGGER plan_versions_locked_immutable
BEFORE UPDATE OF project_id, version, spec_hash, blueprint_hash ON plan_versions
WHEN OLD.status IN ('locked', 'superseded')
BEGIN
    SELECT RAISE(ABORT, 'plan version is locked: definition is immutable');
END;

CREATE TRIGGER plan_versions_no_delete_when_locked
BEFORE DELETE ON plan_versions
WHEN OLD.status IN ('locked', 'superseded')
BEGIN
    SELECT RAISE(ABORT, 'plan version is locked: cannot delete');
END;

CREATE TRIGGER stages_no_insert_when_locked
BEFORE INSERT ON stages
WHEN (SELECT status FROM plan_versions WHERE id = NEW.plan_version_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot add stages');
END;

CREATE TRIGGER stages_no_update_when_locked
BEFORE UPDATE OF plan_version_id, ordinal, name, description, entry_criteria_json, exit_criteria_json ON stages
WHEN (SELECT status FROM plan_versions WHERE id = OLD.plan_version_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: stage definition is immutable');
END;

CREATE TRIGGER stages_no_delete_when_locked
BEFORE DELETE ON stages
WHEN (SELECT status FROM plan_versions WHERE id = OLD.plan_version_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot delete stages');
END;

CREATE TRIGGER phases_no_insert_when_locked
BEFORE INSERT ON phases
WHEN (SELECT p.status FROM plan_versions p
      JOIN stages s ON s.plan_version_id = p.id
      WHERE s.id = NEW.stage_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot add phases');
END;

CREATE TRIGGER phases_no_update_when_locked
BEFORE UPDATE OF stage_id, ordinal, name, description ON phases
WHEN (SELECT p.status FROM plan_versions p
      JOIN stages s ON s.plan_version_id = p.id
      WHERE s.id = OLD.stage_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: phase definition is immutable');
END;

CREATE TRIGGER phases_no_delete_when_locked
BEFORE DELETE ON phases
WHEN (SELECT p.status FROM plan_versions p
      JOIN stages s ON s.plan_version_id = p.id
      WHERE s.id = OLD.stage_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot delete phases');
END;

CREATE TRIGGER tasks_no_insert_when_locked
BEFORE INSERT ON tasks
WHEN (SELECT pv.status FROM plan_versions pv
      JOIN stages s ON s.plan_version_id = pv.id
      JOIN phases ph ON ph.stage_id = s.id
      WHERE ph.id = NEW.phase_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot add tasks');
END;

CREATE TRIGGER tasks_no_update_when_locked
BEFORE UPDATE OF phase_id, ordinal, title, description, min_tier,
    required_capabilities_json, required_evidence_json, lock_keys_json, touches_paths_json ON tasks
WHEN (SELECT pv.status FROM plan_versions pv
      JOIN stages s ON s.plan_version_id = pv.id
      JOIN phases ph ON ph.stage_id = s.id
      WHERE ph.id = OLD.phase_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: task definition is immutable');
END;

CREATE TRIGGER tasks_no_delete_when_locked
BEFORE DELETE ON tasks
WHEN (SELECT pv.status FROM plan_versions pv
      JOIN stages s ON s.plan_version_id = pv.id
      JOIN phases ph ON ph.stage_id = s.id
      WHERE ph.id = OLD.phase_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot delete tasks');
END;

CREATE TRIGGER task_dependencies_no_insert_when_locked
BEFORE INSERT ON task_dependencies
WHEN (SELECT pv.status FROM plan_versions pv
      JOIN stages s ON s.plan_version_id = pv.id
      JOIN phases ph ON ph.stage_id = s.id
      JOIN tasks t ON t.phase_id = ph.id
      WHERE t.id = NEW.task_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot add dependencies');
END;

CREATE TRIGGER task_dependencies_no_update_when_locked
BEFORE UPDATE ON task_dependencies
WHEN (SELECT pv.status FROM plan_versions pv
      JOIN stages s ON s.plan_version_id = pv.id
      JOIN phases ph ON ph.stage_id = s.id
      JOIN tasks t ON t.phase_id = ph.id
      WHERE t.id = OLD.task_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: dependencies are immutable');
END;

CREATE TRIGGER task_dependencies_no_delete_when_locked
BEFORE DELETE ON task_dependencies
WHEN (SELECT pv.status FROM plan_versions pv
      JOIN stages s ON s.plan_version_id = pv.id
      JOIN phases ph ON ph.stage_id = s.id
      JOIN tasks t ON t.phase_id = ph.id
      WHERE t.id = OLD.task_id) = 'locked'
BEGIN
    SELECT RAISE(ABORT, 'plan is locked: cannot delete dependencies');
END;

-- tasks.state only changes through apply_event -------------------------------
-- apply_event inserts the task_transitions row first, then updates the task,
-- so a bare UPDATE cannot satisfy this check.

CREATE TRIGGER tasks_state_requires_transition
BEFORE UPDATE OF state ON tasks
WHEN NEW.state <> OLD.state AND NOT EXISTS (
    SELECT 1 FROM task_transitions
    WHERE task_id = NEW.id
      AND from_state = OLD.state
      AND to_state = NEW.state
      AND id = (SELECT max(id) FROM task_transitions WHERE task_id = NEW.id)
)
BEGIN
    SELECT RAISE(ABORT, 'tasks.state may only change through apply_event');
END;

-- Append-only evidence and reviews ------------------------------------------

CREATE TRIGGER evidence_no_update
BEFORE UPDATE ON evidence
BEGIN
    SELECT RAISE(ABORT, 'evidence is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER evidence_no_delete
BEFORE DELETE ON evidence
BEGIN
    SELECT RAISE(ABORT, 'evidence is append-only: DELETE is forbidden');
END;

CREATE TRIGGER reviews_no_update
BEFORE UPDATE ON reviews
BEGIN
    SELECT RAISE(ABORT, 'reviews are append-only: UPDATE is forbidden');
END;

CREATE TRIGGER reviews_no_delete
BEFORE DELETE ON reviews
BEGIN
    SELECT RAISE(ABORT, 'reviews are append-only: DELETE is forbidden');
END;
