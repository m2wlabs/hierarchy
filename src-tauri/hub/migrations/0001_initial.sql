-- 0001: Phase 1 foundation schema.
--
-- Pre-release note: this file is extended during Phase 1 and frozen once
-- Phase 1 ships. Afterwards, schema changes go into a new migration.

CREATE TABLE app_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

INSERT INTO app_meta (key, value) VALUES ('schema_version', '1');

-- Workspaces -----------------------------------------------------------------

CREATE TABLE workspaces (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL COLLATE NOCASE UNIQUE,
    description    TEXT,
    root_path      TEXT,
    status         TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    last_opened_at INTEGER
);

-- Three-bucket settings (computer / workspace / project). Secrets never live
-- here: they go to the OS keychain.
CREATE TABLE settings (
    scope      TEXT NOT NULL CHECK (scope IN ('computer', 'workspace', 'project')),
    scope_id   TEXT,
    key        TEXT NOT NULL,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (scope, scope_id, key),
    CHECK ((scope = 'computer' AND scope_id IS NULL)
        OR (scope <> 'computer' AND scope_id IS NOT NULL))
);

-- A PRIMARY KEY does not make NULL scope_id unique, so add an expression index.
CREATE UNIQUE INDEX settings_scope_key ON settings (scope, ifnull(scope_id, ''), key);

CREATE TABLE projects (
    id                      TEXT PRIMARY KEY,
    workspace_id            TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    name                    TEXT NOT NULL,
    slug                    TEXT NOT NULL,
    repo_path               TEXT,
    base_branch             TEXT,
    status                  TEXT NOT NULL DEFAULT 'draft'
                                CHECK (status IN ('draft', 'active', 'paused', 'completed', 'archived')),
    current_plan_version_id TEXT,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL,
    UNIQUE (workspace_id, slug)
);

CREATE INDEX projects_workspace ON projects (workspace_id);

-- Audit log: append-only, hash-chained. Triggers that block UPDATE/DELETE are
-- added by P1-5. No FK to workspaces/projects: the ledger must never fail or
-- lose rows because an entity reference is gone.
CREATE TABLE audit_log (
    seq          INTEGER PRIMARY KEY AUTOINCREMENT,
    id           TEXT NOT NULL UNIQUE,
    ts           INTEGER NOT NULL,
    actor_type   TEXT NOT NULL CHECK (actor_type IN ('human', 'agent', 'system', 'policy')),
    actor_id     TEXT,
    action       TEXT NOT NULL,
    entity_type  TEXT NOT NULL,
    entity_id    TEXT,
    workspace_id TEXT,
    project_id   TEXT,
    payload_json TEXT NOT NULL,
    prev_hash    TEXT NOT NULL,
    hash         TEXT NOT NULL
);

CREATE INDEX audit_log_ts ON audit_log (ts);
CREATE INDEX audit_log_entity ON audit_log (entity_type, entity_id);
CREATE INDEX audit_log_workspace ON audit_log (workspace_id);
CREATE INDEX audit_log_project ON audit_log (project_id);

-- System graph (blueprint & live codebase map). Renderer/indexer are Phase 5-6;
-- Phase 1 ships schema and repository only.
CREATE TABLE graph_nodes (
    id            TEXT PRIMARY KEY,
    project_id    TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    graph_kind    TEXT NOT NULL CHECK (graph_kind IN ('blueprint', 'live')),
    node_type     TEXT NOT NULL,
    label         TEXT NOT NULL,
    parent_id     TEXT REFERENCES graph_nodes(id) ON DELETE RESTRICT,
    path          TEXT,
    plan_task_id  TEXT,
    x             REAL,
    y             REAL,
    w             REAL,
    h             REAL,
    status        TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

CREATE INDEX graph_nodes_project_kind ON graph_nodes (project_id, graph_kind);
CREATE INDEX graph_nodes_parent ON graph_nodes (parent_id);
CREATE INDEX graph_nodes_path ON graph_nodes (path);

CREATE TABLE graph_edges (
    id            TEXT PRIMARY KEY,
    project_id    TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    graph_kind    TEXT NOT NULL CHECK (graph_kind IN ('blueprint', 'live')),
    source_id     TEXT NOT NULL REFERENCES graph_nodes(id) ON DELETE RESTRICT,
    target_id     TEXT NOT NULL REFERENCES graph_nodes(id) ON DELETE RESTRICT,
    edge_type     TEXT NOT NULL,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    created_at    INTEGER NOT NULL,
    UNIQUE (project_id, graph_kind, source_id, target_id, edge_type)
);

CREATE INDEX graph_edges_project_kind ON graph_edges (project_id, graph_kind);
CREATE INDEX graph_edges_source ON graph_edges (source_id);
CREATE INDEX graph_edges_target ON graph_edges (target_id);
