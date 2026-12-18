-- 0012: Phase 4 Track B - conversations, Group Chat messages and shared memory.

CREATE TABLE conversations (
    id          TEXT PRIMARY KEY,
    project_id  TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title       TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('group_chat','side_question','direct')),
    task_id     TEXT,
    status      TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived')),
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE INDEX conversations_project ON conversations (project_id, updated_at DESC);

CREATE TABLE messages (
    id                TEXT PRIMARY KEY,
    conversation_id   TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    sender_kind       TEXT NOT NULL CHECK (sender_kind IN ('human','agent','system')),
    sender_id         TEXT,
    sender_name       TEXT NOT NULL,
    sender_tier       TEXT,
    target_agent_id   TEXT,
    body              TEXT NOT NULL,
    workflow_json     TEXT NOT NULL DEFAULT '{}',
    attachments_json  TEXT NOT NULL DEFAULT '[]',
    model_used        TEXT,
    tokens_in         INTEGER NOT NULL DEFAULT 0,
    tokens_out        INTEGER NOT NULL DEFAULT 0,
    created_at        INTEGER NOT NULL
);

CREATE INDEX messages_conversation ON messages (conversation_id, created_at, id);
CREATE INDEX messages_target ON messages (conversation_id, target_agent_id);

CREATE TABLE memory_entries (
    id           TEXT PRIMARY KEY,
    workspace_id TEXT,
    project_id   TEXT,
    task_id      TEXT,
    scope        TEXT NOT NULL CHECK (scope IN ('project','workspace','global')),
    kind         TEXT NOT NULL CHECK (kind IN (
        'lesson','fix','failure_pattern','verified_solution','risk',
        'architectural_decision','compliance_note','policy_exception'
    )),
    title        TEXT NOT NULL,
    body         TEXT NOT NULL,
    tags_json    TEXT NOT NULL DEFAULT '[]',
    upvotes      INTEGER NOT NULL DEFAULT 0,
    reuse_count  INTEGER NOT NULL DEFAULT 0,
    created_by   TEXT,
    promoted_by  TEXT,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

CREATE INDEX memory_entries_scope ON memory_entries (scope, workspace_id, project_id);
CREATE INDEX memory_entries_kind ON memory_entries (kind);

CREATE VIRTUAL TABLE memory_fts USING fts5(
    title,
    body,
    tags,
    content='memory_entries',
    content_rowid='rowid'
);

CREATE TRIGGER memory_entries_ai AFTER INSERT ON memory_entries BEGIN
    INSERT INTO memory_fts(rowid, title, body, tags)
    VALUES (new.rowid, new.title, new.body, new.tags_json);
END;

CREATE TRIGGER memory_entries_ad AFTER DELETE ON memory_entries BEGIN
    INSERT INTO memory_fts(memory_fts, rowid, title, body, tags)
    VALUES ('delete', old.rowid, old.title, old.body, old.tags_json);
END;

CREATE TRIGGER memory_entries_au AFTER UPDATE ON memory_entries BEGIN
    INSERT INTO memory_fts(memory_fts, rowid, title, body, tags)
    VALUES ('delete', old.rowid, old.title, old.body, old.tags_json);
    INSERT INTO memory_fts(rowid, title, body, tags)
    VALUES (new.rowid, new.title, new.body, new.tags_json);
END;
