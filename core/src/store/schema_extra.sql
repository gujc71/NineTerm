CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS audit (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    ts           TEXT    NOT NULL,
    conn_name    TEXT    NOT NULL,
    command      TEXT    NOT NULL,
    reason       TEXT    NOT NULL DEFAULT '',
    risk         TEXT    NOT NULL DEFAULT '',
    decision     TEXT    NOT NULL DEFAULT 'pending',
    sent_command TEXT,
    status       TEXT,
    exit_code    INTEGER
);
CREATE TABLE IF NOT EXISTS transfers (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    ts           TEXT    NOT NULL,
    conn_name    TEXT    NOT NULL,
    direction    TEXT    NOT NULL,
    local_path   TEXT    NOT NULL,
    remote_path  TEXT    NOT NULL,
    reason       TEXT    NOT NULL DEFAULT '',
    decision     TEXT    NOT NULL DEFAULT 'pending',
    result       TEXT,
    size         INTEGER,
    sha256       TEXT,
    backup_path  TEXT,
    detail       TEXT
);
CREATE TABLE IF NOT EXISTS ai_messages (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        TEXT    NOT NULL,
    conn_name TEXT    NOT NULL,
    role      TEXT    NOT NULL,
    content   TEXT    NOT NULL
);
CREATE TABLE IF NOT EXISTS ai_chats (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    conn_id    INTEGER,
    conn_name  TEXT    NOT NULL,
    title      TEXT    NOT NULL,
    state      TEXT    NOT NULL DEFAULT '{}',
    created_at TEXT    NOT NULL,
    updated_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS ai_chats_conn ON ai_chats (conn_id, updated_at);
CREATE TABLE IF NOT EXISTS ai_chat_events (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    chat_id INTEGER NOT NULL REFERENCES ai_chats (id) ON DELETE CASCADE,
    data    TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS ai_chat_events_chat ON ai_chat_events (chat_id, id);
CREATE TABLE IF NOT EXISTS ai_skills (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL UNIQUE,
    description TEXT    NOT NULL,
    body        TEXT    NOT NULL,
    enabled     INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);
