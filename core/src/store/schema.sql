CREATE TABLE IF NOT EXISTS connections (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL,
    host        TEXT    NOT NULL,
    port        INTEGER NOT NULL DEFAULT 22,
    username    TEXT    NOT NULL,
    auth        TEXT    NOT NULL CHECK (auth IN ('password', 'key')),
    key_path    TEXT,
    encoding    TEXT    NOT NULL DEFAULT 'utf-8',
    shell_integration INTEGER NOT NULL DEFAULT 1,
    ai_enabled  INTEGER NOT NULL DEFAULT 1,
    guide_path  TEXT,
    protocol    TEXT    NOT NULL DEFAULT 'ssh',
    workspace_path TEXT,
    aggregate_only INTEGER NOT NULL DEFAULT 0,
    extra       TEXT,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);
