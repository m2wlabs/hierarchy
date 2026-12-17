-- 0004: human signoffs for stages whose criteria need one.

CREATE TABLE stage_signoffs (
    stage_id  TEXT PRIMARY KEY REFERENCES stages(id) ON DELETE RESTRICT,
    signed_by TEXT NOT NULL,
    signed_at INTEGER NOT NULL
);
