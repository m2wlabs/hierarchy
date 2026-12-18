-- Phase 4 Track C: WebGL2 System Canvas, live codebase map, drift ledger,
-- immutable plan snapshots, icon cache and change orders.

ALTER TABLE graph_nodes ADD COLUMN zoom_level INTEGER NOT NULL DEFAULT 0 CHECK (zoom_level BETWEEN 0 AND 3);
ALTER TABLE graph_nodes ADD COLUMN lane TEXT CHECK (lane IN ('client','edge','api','service','worker','data','external'));
ALTER TABLE graph_nodes ADD COLUMN icon_library TEXT;
ALTER TABLE graph_nodes ADD COLUMN icon_name TEXT;
ALTER TABLE graph_nodes ADD COLUMN icon_palette INTEGER NOT NULL DEFAULT 0;
ALTER TABLE graph_nodes ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE graph_nodes ADD COLUMN mapped_state TEXT NOT NULL DEFAULT 'mapped' CHECK (mapped_state IN ('mapped','unmapped','ghost','drift'));
ALTER TABLE graph_nodes ADD COLUMN blueprint_node_id TEXT REFERENCES graph_nodes(id) ON DELETE SET NULL;
ALTER TABLE graph_nodes ADD COLUMN path_globs_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE graph_nodes ADD COLUMN contract_kind TEXT CHECK (contract_kind IN ('api_route','rpc','db_table','queue_topic','event','interface'));
ALTER TABLE graph_nodes ADD COLUMN agent_id TEXT;
ALTER TABLE graph_nodes ADD COLUMN phase_id TEXT;
ALTER TABLE graph_nodes ADD COLUMN updated_by TEXT NOT NULL DEFAULT 'system';

ALTER TABLE graph_edges ADD COLUMN label TEXT;
ALTER TABLE graph_edges ADD COLUMN direction TEXT NOT NULL DEFAULT 'uni' CHECK (direction IN ('uni','bi'));
ALTER TABLE graph_edges ADD COLUMN source_port TEXT NOT NULL DEFAULT 'E' CHECK (source_port IN ('N','S','E','W'));
ALTER TABLE graph_edges ADD COLUMN target_port TEXT NOT NULL DEFAULT 'W' CHECK (target_port IN ('N','S','E','W'));
ALTER TABLE graph_edges ADD COLUMN waypoints_json TEXT;
ALTER TABLE graph_edges ADD COLUMN drift_status TEXT NOT NULL DEFAULT 'ok' CHECK (drift_status IN ('ok','undeclared','forbidden','missing'));
ALTER TABLE graph_edges ADD COLUMN blueprint_edge_id TEXT REFERENCES graph_edges(id) ON DELETE SET NULL;
ALTER TABLE graph_edges ADD COLUMN evidence_paths_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE graph_edges ADD COLUMN updated_by TEXT NOT NULL DEFAULT 'system';

CREATE TABLE graph_snapshots (
  id              TEXT PRIMARY KEY,
  project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  plan_version_id TEXT NOT NULL REFERENCES plan_versions(id) ON DELETE RESTRICT,
  nodes_json      TEXT NOT NULL,
  edges_json      TEXT NOT NULL,
  checksum_sha256 TEXT NOT NULL,
  locked_by       TEXT NOT NULL,
  locked_at       INTEGER NOT NULL
);

CREATE TRIGGER graph_snapshots_no_update BEFORE UPDATE ON graph_snapshots
BEGIN SELECT RAISE(ABORT, 'graph_snapshots are immutable'); END;
CREATE TRIGGER graph_snapshots_no_delete BEFORE DELETE ON graph_snapshots
BEGIN SELECT RAISE(ABORT, 'graph_snapshots are immutable'); END;

CREATE TABLE graph_drift_violations (
  id              TEXT PRIMARY KEY,
  project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  task_id         TEXT REFERENCES tasks(id),
  kind            TEXT NOT NULL CHECK (kind IN ('forbidden_edge','undeclared_edge','boundary_escape','missing_target')),
  source_node_id  TEXT,
  target_node_id  TEXT,
  live_edge_id    TEXT,
  message         TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','fixed','amended_by_change_order')),
  resolved_by     TEXT,
  resolved_at     INTEGER,
  created_at      INTEGER NOT NULL
);

CREATE TABLE icon_cache (
  library         TEXT NOT NULL,
  name            TEXT NOT NULL,
  svg_body        TEXT NOT NULL,
  view_box        TEXT NOT NULL DEFAULT '0 0 24 24',
  palette         INTEGER NOT NULL DEFAULT 0,
  category        TEXT,
  source          TEXT NOT NULL CHECK (source IN ('core','iconify','custom')),
  cached_at       INTEGER NOT NULL,
  PRIMARY KEY (library, name)
);

CREATE TABLE graph_change_orders (
  id              TEXT PRIMARY KEY,
  project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
  plan_version_id TEXT NOT NULL REFERENCES plan_versions(id) ON DELETE RESTRICT,
  proposed_by     TEXT NOT NULL,
  rationale       TEXT NOT NULL,
  proposal_json   TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected')),
  applied_by      TEXT,
  applied_at      INTEGER,
  created_at      INTEGER NOT NULL
);

CREATE INDEX graph_nodes_project_zoom ON graph_nodes (project_id, graph_kind, zoom_level);
CREATE INDEX graph_nodes_unmapped ON graph_nodes (project_id, graph_kind, mapped_state);
CREATE INDEX graph_nodes_blueprint_link ON graph_nodes (blueprint_node_id);
CREATE INDEX graph_drift_open ON graph_drift_violations (project_id, status);
CREATE INDEX graph_change_orders_project ON graph_change_orders (project_id, status);
