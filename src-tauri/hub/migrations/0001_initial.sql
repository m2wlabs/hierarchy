-- 0001: Phase 1 foundation. Minimal for now; extended by P1-4 in the same
-- pre-release migration (checksums freeze once Phase 1 ships).

CREATE TABLE app_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

INSERT INTO app_meta (key, value) VALUES ('schema_version', '1');
